//! 起動時の方針の選択と、使えないサンドボックスで続ける条件を確かめる（実装プラン P3-02）。

#[path = "../../../tests/support/temporary_cleanup.rs"]
mod temporary_cleanup;

use std::cell::Cell;
use std::error::Error;
use std::fs;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use super::*;
use crate::provider::UserPartKind;

fn test_processor() -> Result<PathBuf, Box<dyn Error>> {
    Ok(fs::canonicalize(
        std::env::var_os("BENITOITEH_TEST_BENITOITE")
            .filter(|path| !path.is_empty())
            .ok_or(
                "BENITOITEH_TEST_BENITOITE is required: set it to a benitoite v0.0.15 executable.",
            )?,
    )?)
}
fn prepare(
    args: &ExecArgs,
    overrides: Option<&SessionOverrides>,
    paths: &DataPaths,
    check: impl FnMut(&Path, &Path) -> Result<(), SandboxError>,
    confirm: &mut dyn FnMut(&ModeChange) -> bool,
) -> Result<Prepared, PreparationError> {
    prepare_with_trust(args, overrides, paths, check, confirm, &mut |_| {
        Some(TrustAnswer::Session(false))
    })
}
fn prepare_with_trust(
    args: &ExecArgs,
    overrides: Option<&SessionOverrides>,
    paths: &DataPaths,
    mut check: impl FnMut(&Path, &Path) -> Result<(), SandboxError>,
    confirm: &mut dyn FnMut(&ModeChange) -> bool,
    confirm_trust: &mut dyn FnMut(&TrustRequest) -> Option<TrustAnswer>,
) -> Result<Prepared, PreparationError> {
    // 並行するテストの fork が継承した錠は exec まで残る。再開時の Locked だけを
    // 短時間待ち、本当に錠を放さない退行とほかの誤りは失敗にする（設計書 07-01）。
    let started = Instant::now();
    loop {
        let mut processor_change = |_: &ProcessorChange| false;
        match super::prepare(
            args,
            overrides,
            paths,
            |helper, scratch, _| check(helper, scratch),
            QueryLauncher::TestDirect,
            StartupPrompts {
                mode_change: confirm,
                processor_change: &mut processor_change,
                trust: confirm_trust,
            },
        ) {
            Err(PreparationError {
                error: StartupError::Session(SessionError::Locked),
                ..
            }) if args.resume.is_some() && started.elapsed() < Duration::from_secs(2) => {
                thread::sleep(Duration::from_millis(20));
            }
            result => return result,
        }
    }
}

/// テストが手放したセッションを開く。prepare と同じく、ほかのテストの fork が継承した錠は
/// exec まで残るので、Locked だけを短時間待つ
/// （docs/plan/results/P5-42-other-test-files.md「直し方と確かめ」）。
fn open_released(paths: &DataPaths, id: &SessionId) -> Result<Session, SessionError> {
    let started = Instant::now();
    loop {
        match Session::open(paths, id) {
            Err(SessionError::Locked) if started.elapsed() < Duration::from_secs(2) => {
                thread::sleep(Duration::from_millis(20));
            }
            result => return result,
        }
    }
}
fn prepare_new(
    args: &ExecArgs,
    current: &crate::agent::AgentStatus,
    paths: &DataPaths,
    check: impl FnOnce(&Path, &Path) -> Result<(), SandboxError>,
) -> Result<Prepared, PreparationError> {
    let mut trust = |_: &TrustRequest| Some(TrustAnswer::Session(false));
    super::prepare_new(
        args,
        current,
        paths,
        |helper, scratch, _| check(helper, scratch),
        QueryLauncher::TestDirect,
        &mut trust,
    )
}

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Result<Self, Box<dyn Error>> {
        let id = SessionId::generate(SystemTime::now())?;
        let root = std::env::temp_dir().join(format!("benitoiteh-normal-startup-{id}"));
        fs::create_dir(&root)?;
        Ok(Self(fs::canonicalize(root)?))
    }

    fn paths(&self, normal: &str) -> Result<DataPaths, Box<dyn Error>> {
        for name in ["home", "project", "tmp", "config/benitoiteh"] {
            fs::create_dir_all(self.0.join(name))?;
        }
        let paths = DataPaths::from_values(
            Some(&self.0.join("home")),
            Some(&self.0.join("config")),
            Some(&self.0.join("state")),
            Some(&self.0.join("tmp")),
        )?;
        fs::write(
            &paths.config_file,
            format!(
                "default_mode = 'normal'\ndefault_provider = 'mock'\n[providers.mock]\nkind = 'openai-chat'\nmodel = 'mock'\n[benitoite]\npath = {}\n[normal]\n{normal}\n",
                serde_json::to_string(&test_processor()?)?
            ),
        )?;
        Ok(paths)
    }

    fn args(&self, options: &[&str]) -> Result<ExecArgs, Box<dyn Error>> {
        let mut args = ExecArgs::parse(options.iter().copied().chain(["request"]))?;
        args.project = Some(self.0.join("project"));
        Ok(args)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _removed = fs::remove_dir_all(&self.0);
    }
}

// 関門: プロジェクトの Skill とモデルの指定は、信頼した後にだけ使う。覚える答えは根ごとに保存して
// 次の起動で尋ねず、この起動だけの答えと --trust-project は保存しない。/new は同じ決定を使い回す。
// 信頼を要するものがないプロジェクトでは尋ねない（設計書 03-01「Project trust」）。
#[test]
fn project_skills_and_model_follow_the_trust_decision() -> Result<(), Box<dyn Error>> {
    let f = Fixture::new()?;
    let paths = f.paths("sandbox = 'danger-full-access'")?;
    let project = f.0.join("project");
    let asked = Cell::new(0_u32);
    let start = |options: &[&str], answer: TrustAnswer| -> Result<Prepared, Box<dyn Error>> {
        prepare_with_trust(
            &f.args(options)?,
            None,
            &paths,
            |_, _| Ok(()),
            &mut |_| false,
            &mut |request| {
                assert_eq!(request.root, project);
                asked.set(asked.get().saturating_add(1));
                Some(answer)
            },
        )
        .map_err(|error| error.to_string().into())
    };
    let loaded = |prepared: &Prepared| {
        let status = prepared.agent.status();
        (
            status.skills.iter().any(|skill| skill.name == "demo"),
            status.model == "project-model",
        )
    };
    drop(start(&["--mode", "normal"], TrustAnswer::Session(true))?);
    assert_eq!(asked.get(), 0);
    fs::create_dir_all(project.join(".agents/skills/demo"))?;
    fs::write(
        project.join(".agents/skills/demo/SKILL.md"),
        "---\nname: demo\ndescription: Demo skill.\n---\nBody\n",
    )?;
    fs::create_dir_all(project.join(".benitoiteh"))?;
    fs::write(
        project.join(".benitoiteh/config.toml"),
        "model = 'project-model'\n",
    )?;
    // この起動だけの答えは保存しないので、毎回尋ねる。
    for (answer, expected) in [
        (TrustAnswer::Session(false), (false, false)),
        (TrustAnswer::Session(true), (true, true)),
    ] {
        let before = asked.get();
        let prepared = start(&["--mode", "normal"], answer)?;
        assert_eq!(asked.get(), before.saturating_add(1));
        assert_eq!(loaded(&prepared), expected, "{answer:?}");
        assert_eq!(
            prepared
                .diagnostics
                .iter()
                .any(|line| line.contains("is not trusted")),
            !expected.0,
            "{:?}",
            prepared.diagnostics
        );
        if expected.0 {
            // /new は、尋ねずに同じ決定を使い回す。
            let status = prepared.agent.status();
            let renewed = prepare_new(&f.args(&["--mode", "normal"])?, &status, &paths, |_, _| {
                Ok(())
            })
            .map_err(|error| error.to_string())?;
            assert_eq!(loaded(&renewed), (true, true));
        }
    }
    // 覚える答えは保存し、次の起動では尋ねない。
    drop(start(&["--mode", "normal"], TrustAnswer::Remember(false))?);
    let before = asked.get();
    let prepared = start(&["--mode", "normal"], TrustAnswer::Session(true))?;
    assert_eq!(asked.get(), before);
    assert_eq!(loaded(&prepared), (false, false));
    drop(prepared);
    // --trust-project は、その一回だけ信頼し、保存した決定を変えない。
    let prepared = start(
        &["--mode", "normal", "--trust-project"],
        TrustAnswer::Session(false),
    )?;
    assert_eq!(asked.get(), before);
    assert_eq!(loaded(&prepared), (true, true));
    drop(prepared);
    assert_eq!(
        crate::config::trust::TrustStore::open(&paths)?
            .get(&project)?
            .map(|decision| decision.trusted),
        Some(false)
    );
    drop(start(&["--mode", "normal"], TrustAnswer::Session(true))?);
    assert_eq!(asked.get(), before);

    // 信頼して覚えた後に信頼を要する置き場所が増えたら、尋ね直す。サンドボックスの中から作られうる
    // 入れ子の `pkg/.agents` を、根の決定のまま尋ねずに読まない（設計書 03-01「Project trust」）。
    // 置き場所の一覧を持たない前の版の決定は、置き場所がすべて増えたものとする。
    fs::create_dir(project.join(".git"))?;
    let store = crate::config::trust::TrustStore::open(&paths)?;
    store.set(
        &project,
        &crate::config::trust::Decision {
            trusted: true,
            locations: Default::default(),
        },
    )?;
    let package = project.join("pkg");
    let added = std::cell::RefCell::new(Vec::new());
    let start_in = |directory: &std::path::Path,
                    answer: Option<TrustAnswer>|
     -> Result<Prepared, Box<dyn Error>> {
        let mut args = f.args(&["--mode", "normal"])?;
        args.project = Some(directory.to_path_buf());
        added.borrow_mut().clear();
        prepare_with_trust(
            &args,
            None,
            &paths,
            |_, _| Ok(()),
            &mut |_| false,
            &mut |request| {
                assert_eq!(request.root, project);
                *added.borrow_mut() = request.added.clone();
                asked.set(asked.get().saturating_add(1));
                // None の答えは、非対話の起動と同じく、この起動だけ信頼しない。
                Some(answer.unwrap_or(TrustAnswer::Session(false)))
            },
        )
        .map_err(|error| error.to_string().into())
    };
    let before = asked.get();
    let prepared = start_in(&project, Some(TrustAnswer::Remember(true)))?;
    assert_eq!(asked.get(), before.saturating_add(1));
    assert_eq!(
        *added.borrow(),
        [".agents/skills", ".benitoiteh/config.toml"].map(std::path::PathBuf::from)
    );
    assert_eq!(loaded(&prepared), (true, true));
    drop(prepared);
    // 覚えた置き場所だけなら、根からも、新しい置き場所のない下のディレクトリからも尋ねない。
    fs::create_dir_all(&package)?;
    for directory in [&project, &package] {
        let prepared = start_in(directory, None)?;
        assert_eq!(asked.get(), before.saturating_add(1));
        assert!(
            prepared
                .agent
                .status()
                .skills
                .iter()
                .any(|skill| skill.name == "demo")
        );
    }
    fs::create_dir_all(package.join(".agents/skills/planted"))?;
    fs::write(
        package.join(".agents/skills/planted/SKILL.md"),
        "---\nname: planted\ndescription: Planted skill.\n---\nBody\n",
    )?;
    let planted = |prepared: &Prepared| {
        prepared
            .agent
            .status()
            .skills
            .iter()
            .any(|skill| skill.name == "planted")
    };
    // 信頼しない答え（非対話の起動と同じ）では読まず、増えた置き場所を示す。決定は変えない。
    let prepared = start_in(&package, None)?;
    assert_eq!(asked.get(), before.saturating_add(2));
    assert_eq!(
        *added.borrow(),
        [std::path::PathBuf::from("pkg/.agents/skills")]
    );
    assert!(!planted(&prepared));
    assert!(
        prepared
            .diagnostics
            .iter()
            .any(|line| line.contains("before these locations appeared")
                && line.contains("pkg/.agents/skills")),
        "{:?}",
        prepared.diagnostics
    );
    drop(prepared);
    // 信頼して覚えれば、一覧に足して、次からは尋ねない。根の置き場所の一覧も残る。
    drop(start_in(&package, Some(TrustAnswer::Remember(true)))?);
    assert_eq!(asked.get(), before.saturating_add(3));
    for directory in [&package, &project] {
        drop(start_in(directory, None)?);
    }
    assert_eq!(asked.get(), before.saturating_add(3));
    assert!(planted(&start_in(&package, None)?));
    Ok(())
}

/// 起動の信頼を、git の根 `root` の下の `root/pkg` をプロジェクトにして決める。
fn trust_from_a_parent_repository(
    f: &Fixture,
    paths: &DataPaths,
    answer: TrustAnswer,
) -> Result<(ExecArgs, crate::agent::AgentStatus, Prepared), Box<dyn Error>> {
    // home は git の根の外に置く。根の下に置くと、探す範囲がプロジェクトまでに
    // 狭まり、祖先の置き場所を確かめられない。
    let root = f.0.join("repo");
    let project = root.join("pkg");
    fs::create_dir_all(&project)?;
    fs::create_dir_all(root.join(".git"))?;
    fs::create_dir_all(project.join(".agents/skills/demo"))?;
    fs::write(
        project.join(".agents/skills/demo/SKILL.md"),
        "---\nname: demo\ndescription: Demo skill.\n---\nBody\n",
    )?;
    let mut args = f.args(&["--mode", "normal"])?;
    args.project = Some(project);
    let mut confirm = |_: &TrustRequest| Some(answer);
    let prepared = prepare_with_trust(
        &args,
        None,
        paths,
        |_, _| Ok(()),
        &mut |_| false,
        &mut confirm,
    )
    .map_err(|error| error.to_string())?;
    let status = prepared.agent.status();
    Ok((args, status, prepared))
}

// 関門: `/new` は同じ根の前の信頼を使い回すが、祖先の側に置き場所が増えていれば、
// 保存した一覧ではなく前の決定の一覧と照らして尋ね直す。`[s]` の一覧も同じように使う
// （設計書 03-01「Project trust」）。
#[test]
fn new_session_asks_before_reusing_trust_when_locations_increase() -> Result<(), Box<dyn Error>> {
    let f = Fixture::new()?;
    let paths = f.paths("sandbox = 'danger-full-access'")?;
    let (args, status, prepared) =
        trust_from_a_parent_repository(&f, &paths, TrustAnswer::Remember(true))?;
    let trust = status.project_trust.clone().ok_or("missing trust")?;
    assert!(trust.trusted);
    assert_eq!(
        trust.locations,
        [PathBuf::from("pkg/.agents/skills")].into_iter().collect()
    );
    // 置き場所が増えていなければ尋ねずに同じ決定を使い回す。
    let mut asked = 0;
    let mut none = |_: &TrustRequest| {
        asked += 1;
        Some(TrustAnswer::Session(false))
    };
    let renewed = super::prepare_new(
        &args,
        &status,
        &paths,
        |_, _, _| Ok(()),
        QueryLauncher::TestDirect,
        &mut none,
    )
    .map_err(|error| error.to_string())?;
    assert_eq!(asked, 0);
    assert_eq!(renewed.agent.status().project_trust, Some(trust.clone()));
    drop(renewed);
    // 祖先の側に置き場所を足す。
    fs::create_dir_all(f.0.join("repo/.agents/skills/extra"))?;
    fs::write(
        f.0.join("repo/.agents/skills/extra/SKILL.md"),
        "---\nname: extra\ndescription: Extra skill.\n---\nBody\n",
    )?;
    for answer in [
        TrustAnswer::Remember(true),
        TrustAnswer::Session(true),
        TrustAnswer::Remember(false),
        TrustAnswer::Session(false),
    ] {
        let mut added = None;
        let mut confirm = |request: &TrustRequest| {
            added = Some(request.added.clone());
            Some(answer)
        };
        let renewed = super::prepare_new(
            &args,
            &status,
            &paths,
            |_, _, _| Ok(()),
            QueryLauncher::TestDirect,
            &mut confirm,
        )
        .map_err(|error| error.to_string())?;
        assert_eq!(
            added,
            Some(vec![PathBuf::from(".agents/skills")]),
            "{answer:?}"
        );
        let trust = renewed
            .agent
            .status()
            .project_trust
            .clone()
            .ok_or("missing trust")?;
        let trusted = matches!(
            answer,
            TrustAnswer::Remember(true) | TrustAnswer::Session(true)
        );
        assert_eq!(trust.trusted, trusted, "{answer:?}");
        let has_extra = renewed
            .agent
            .status()
            .skills
            .iter()
            .any(|skill| skill.name == "extra");
        assert_eq!(has_extra, trusted, "{answer:?}");
        if trusted {
            // 信頼する答えは、前の一覧に今の置き場所を足して次のセッションへ渡す。
            assert!(trust.locations.contains(&PathBuf::from(".agents/skills")));
            assert!(
                trust
                    .locations
                    .contains(&PathBuf::from("pkg/.agents/skills"))
            );
        } else {
            assert!(trust.locations.is_empty());
        }
        if matches!(answer, TrustAnswer::Remember(true)) {
            let stored = crate::config::trust::TrustStore::open(&paths)?
                .get(&f.0.join("repo"))?
                .ok_or("missing stored decision")?;
            assert!(stored.locations.contains(".agents/skills"), "{stored:?}");
            assert!(
                stored.locations.contains("pkg/.agents/skills"),
                "{stored:?}"
            );
        }
        drop(renewed);
    }
    drop(prepared);
    Ok(())
}

// 関門: `/fork` も `/new` と同じく、置き場所が増えていれば前の信頼を使い回す前に尋ねる
// （設計書 03-01「Project trust」）。
#[test]
fn fork_asks_before_reusing_trust_when_locations_increase() -> Result<(), Box<dyn Error>> {
    let f = Fixture::new()?;
    let paths = f.paths("sandbox = 'danger-full-access'")?;
    let (args, status, mut prepared) =
        trust_from_a_parent_repository(&f, &paths, TrustAnswer::Remember(true))?;
    // 現在の要求の時点を持つために、取り消した要求を一つ記録する。
    let (events, _received) = mpsc::sync_channel(64);
    prepared.agent.run(
        "saved request".into(),
        Arc::new(AtomicBool::new(true)),
        events,
    )?;
    fs::create_dir_all(f.0.join("repo/.agents/skills/extra"))?;
    fs::write(
        f.0.join("repo/.agents/skills/extra/SKILL.md"),
        "---\nname: extra\ndescription: Extra skill.\n---\nBody\n",
    )?;
    let mut added = None;
    let mut confirm = |request: &TrustRequest| {
        added = Some(request.added.clone());
        Some(TrustAnswer::Remember(true))
    };
    let (forked, request) = super::prepare_fork(
        &args,
        super::ForkRequest {
            current: &status,
            session: &prepared.session,
            target: session::ForkTarget::Current,
        },
        &paths,
        |_, _, _| Ok(()),
        QueryLauncher::TestDirect,
        &mut confirm,
    )
    .map_err(|error| error.to_string())?;
    assert_eq!(added, Some(vec![PathBuf::from(".agents/skills")]));
    assert!(request.is_none());
    let trust = forked
        .agent
        .status()
        .project_trust
        .clone()
        .ok_or("missing trust")?;
    assert!(trust.trusted);
    assert!(trust.locations.contains(&PathBuf::from(".agents/skills")));
    assert!(
        trust
            .locations
            .contains(&PathBuf::from("pkg/.agents/skills"))
    );
    assert!(
        forked
            .agent
            .status()
            .skills
            .iter()
            .any(|skill| skill.name == "extra")
    );
    Ok(())
}

// 作成時の関門: プロジェクトの雛形だけでも信頼を尋ね、信頼したときだけ読む。利用者の雛形はいつも読み、
// exec（非対話）ではどちらも読まない（設計書 05-02「User-defined commands」）。
#[test]
fn project_prompt_templates_follow_the_trust_decision() -> Result<(), Box<dyn Error>> {
    let f = Fixture::new()?;
    let paths = f.paths("sandbox = 'danger-full-access'")?;
    let project = f.0.join("project");
    fs::create_dir_all(paths.config_dir.join("prompts"))?;
    fs::write(paths.config_dir.join("prompts/mine.md"), "Mine.")?;
    fs::create_dir_all(project.join(".agents/prompts"))?;
    fs::write(project.join(".agents/prompts/plan.md"), "Plan.")?;
    let asked = Cell::new(0_u32);
    for (interactive, answer, expected) in [
        (true, false, vec!["mine"]),
        (true, true, vec!["mine", "plan"]),
        (false, true, vec![]),
    ] {
        let mut args = if interactive {
            ExecArgs::parse_interactive(["--mode", "normal"])?
        } else {
            f.args(&["--mode", "normal"])?
        };
        args.project = Some(project.clone());
        let before = asked.get();
        let prepared = prepare_with_trust(
            &args,
            None,
            &paths,
            |_, _| Ok(()),
            &mut |_| false,
            &mut |request| {
                assert!(request.prompts && !request.skills && !request.plugins);
                asked.set(asked.get().saturating_add(1));
                Some(TrustAnswer::Session(answer))
            },
        )
        .map_err(|error| error.to_string())?;
        assert_eq!(asked.get(), before.saturating_add(1));
        assert_eq!(
            prepared
                .status
                .templates
                .iter()
                .map(|template| template.name.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(
            prepared
                .diagnostics
                .iter()
                .any(|line| line.contains("project prompt templates")),
            !answer,
            "{:?}",
            prepared.diagnostics
        );
    }
    Ok(())
}

// 関門: cleanup の報告だけでは起動処理による通知の取り落としを捕まえない。
// 他の起動テストと同じ準備の入口から、成功と画面へ渡す診断を確かめる。
#[test]
fn startup_continues_with_a_diagnostic_when_session_cleanup_fails() -> Result<(), Box<dyn Error>> {
    if rustix::process::geteuid().is_root() {
        eprintln!("Skipped cleanup startup check: root can read mode 000 directories.");
        return Ok(());
    }
    // 消し損ねたセッションは墓標の名前に替わるので、sessions の下の項目ごとに戻す。
    struct Restore(PathBuf);
    impl Drop for Restore {
        fn drop(&mut self) {
            for entry in fs::read_dir(&self.0).into_iter().flatten().flatten() {
                let _restored = fs::set_permissions(
                    entry.path().join("blocked"),
                    fs::Permissions::from_mode(0o700),
                );
            }
        }
    }
    let fixture = Fixture::new()?;
    let paths = fixture.paths("sandbox = 'danger-full-access'")?;
    let stale = Session::create(&paths, SessionId::generate(SystemTime::now())?)?;
    let id = stale.id().clone();
    let directory = stale.directory().to_owned();
    fs::File::open(directory.join("session.jsonl"))?.set_modified(SystemTime::UNIX_EPOCH)?;
    let blocked = directory.join("blocked");
    fs::create_dir(&blocked)?;
    fs::write(blocked.join("keep"), b"keep")?;
    fs::set_permissions(&blocked, fs::Permissions::from_mode(0o000))?;
    let _restore = Restore(paths.sessions_dir.clone());
    drop(stale);
    let prepared = prepare(
        &fixture.args(&[])?,
        None,
        &paths,
        |_, _| Ok(()),
        &mut |_| false,
    )
    .map_err(|error| error.to_string())?;
    assert_ne!(prepared.agent.status().session_id, id.as_str());
    assert!(
        prepared
            .diagnostics
            .iter()
            .any(|message| message.contains("Could not clean up session")
                && message.contains(id.as_str()))
    );
    // 錠を持ったまま墓標の名前で残り、次の掃除で消せる（設計書 01-05「Record retention period」）。
    assert!(!directory.exists());
    let prefix = format!(".removing-{id}-");
    assert!(fs::read_dir(&paths.sessions_dir)?.flatten().any(|entry| {
        entry.file_name().to_string_lossy().starts_with(&prefix)
            && entry.path().join("lock").exists()
    }));
    Ok(())
}

// 関門: Linux で制限モードを起動するときは、doctor と同じ守る範囲の狭さを起動の通知に示す。
// 通常モードでは示さない（設計書 03-01「Scope of guarantees on Linux」）。
#[cfg(target_os = "linux")]
#[test]
fn linux_restricted_startup_notice_carries_the_scope_and_normal_does_not()
-> Result<(), Box<dyn Error>> {
    use crate::agent::AgentEvent;
    for (options, restricted) in [
        (vec!["--mode", "restricted"], true),
        (
            vec!["--mode", "normal", "--sandbox", "workspace-write"],
            false,
        ),
    ] {
        let f = Fixture::new()?;
        let paths = f.paths("sandbox = 'workspace-write'")?;
        let args = f.args(&options)?;
        let prepared = prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false)
            .map_err(|error| error.to_string())?;
        let Prepared { mut agent, .. } = prepared;
        let (sender, receiver) = mpsc::sync_channel(64);
        agent.run("request".into(), Arc::new(AtomicBool::new(true)), sender)?;
        let start = receiver.into_iter().next().ok_or("missing session_start")?;
        let AgentEvent::SessionStart { notice, .. } = &start else {
            return Err("missing session_start".into());
        };
        let notice = notice.as_deref().unwrap_or("");
        assert_eq!(
            notice.contains(text::LINUX_SCOPE),
            restricted,
            "{options:?}: {notice}"
        );
    }
    Ok(())
}

// 作成時の関門: 実際の起動の設定解決とループを通す。OS の機能の欠落だけを差し替える
// （P3-02 の明示した指示）。方針の単体の検査では、起動時の渡し忘れを検出できない。
#[test]
fn startup_selects_policy_and_fails_closed_unless_explicitly_disabled() -> Result<(), Box<dyn Error>>
{
    for (normal, options, available, expected, probe_expected, disabled) in [
        ("", vec![], true, Some("workspace"), true, false),
        (
            "sandbox = 'read-only'\nnetwork = true",
            vec![],
            true,
            Some("read-only"),
            true,
            false,
        ),
        (
            "sandbox = 'read-only'\nnetwork = true",
            vec!["--sandbox", "workspace-write"],
            true,
            Some("network"),
            true,
            false,
        ),
        (
            "sandbox = 'danger-full-access'",
            vec![],
            false,
            Some("none"),
            true,
            false,
        ),
        ("", vec![], false, None, true, false),
        ("sandbox = 'read-only'", vec![], false, None, true, false),
        ("", vec!["--no-sandbox"], false, Some("none"), true, true),
        (
            "",
            vec!["--no-sandbox", "--approval", "never"],
            true,
            Some("workspace"),
            true,
            false,
        ),
    ] {
        let f = Fixture::new()?;
        // 利用者の approval は exec には適用しない。
        let paths = f.paths(&format!("{normal}\napproval = 'untrusted'"))?;
        let args = f.args(&options)?;
        let probed = Cell::new(false);
        let prepared = prepare(
            &args,
            None,
            &paths,
            |helper, scratch| {
                probed.set(true);
                assert!(helper.is_absolute());
                assert!(scratch.starts_with(&paths.sessions_dir));
                assert_eq!(scratch.file_name(), Some(std::ffi::OsStr::new("sandbox")));
                assert_eq!(
                    fs::metadata(scratch)
                        .map_err(SandboxError::Io)?
                        .permissions()
                        .mode()
                        & 0o7777,
                    0o700
                );
                if available {
                    Ok(())
                } else {
                    Err(SandboxError::Unavailable)
                }
            },
            &mut |_| false,
        );
        assert_eq!(probed.get(), probe_expected);
        let Some(expected) = expected else {
            assert!(matches!(
                prepared,
                Err(PreparationError {
                    error: StartupError::Sandbox(SandboxError::Unavailable),
                    ..
                })
            ));
            temporary_cleanup::check_temporary_root(&paths.temporary_root)?;
            continue;
        };
        let Prepared {
            mut agent, session, ..
        } = prepared.map_err(|e| io::Error::other(e.to_string()))?;
        let (sender, receiver) = mpsc::sync_channel(64);
        // 依頼と開始通知を記録した後、API を呼ぶ前に取り消す。
        agent.run("request".into(), Arc::new(AtomicBool::new(true)), sender)?;
        let events = receiver.into_iter().collect::<Vec<_>>();
        let start = events.first().ok_or("missing session_start")?;
        assert!(
            matches!(start, crate::agent::AgentEvent::SessionStart { notice: Some(notice), .. }
            if notice.contains(text::SANDBOX_DISABLED) == disabled)
        );
        let environment = agent
            .conversation()
            .items
            .iter()
            .find_map(|item| match item {
                Item::UserMessage(message) => message
                    .parts
                    .iter()
                    .find(|part| part.kind == UserPartKind::Environment)
                    .map(|part| part.text.as_str()),
                Item::AssistantTurn(_) | Item::ToolResult(_) => None,
            })
            .ok_or("missing environment")?;
        match expected {
            "none" => {
                assert!(environment.contains("<writable_roots>[]</writable_roots>"));
                assert!(environment.contains("<network>allowed</network>"));
            }
            "read-only" => {
                assert!(!environment.contains(&format!("\"{}\"", f.0.join("project").display())));
                assert!(environment.contains("<network>denied</network>"));
            }
            _ => {
                assert!(environment.contains(&format!("\"{}\"", f.0.join("project").display())));
                assert!(environment.contains(if expected == "network" {
                    "<network>allowed</network>"
                } else {
                    "<network>denied</network>"
                }));
            }
        }
        assert_eq!(
            fs::metadata(paths.data_dir.join("placeholders"))?
                .permissions()
                .mode()
                & 0o7777,
            0o700
        );
        drop(agent);
        drop(session);
        temporary_cleanup::check_temporary_root(&paths.temporary_root)?;
    }
    Ok(())
}

// 統合テストと同じ模擬の提供者を使う。この起動の検査では SSE の一括送信だけを使う。
#[allow(dead_code)]
#[path = "../../../tests/support/mock_provider.rs"]
mod mock_provider;

// 作成時の関門: --no-sandbox の起動で選んだ方針を落とす退行を捕まえる。
// P3-04 の指示に従い、OS の機能が使えないことだけを差し替える。
#[test]
fn unavailable_sandbox_keeps_write_approval_policy_and_configured_roots()
-> Result<(), Box<dyn Error>> {
    use mock_provider::{MockProvider, ResponseScript};
    use serde_json::json;
    for (sandbox, location, denied) in [
        ("workspace-write", "project/.benitoiteh/blocked", true),
        ("read-only", "project/blocked", true),
        ("workspace-write", "additional/allowed", false),
    ] {
        let f = Fixture::new()?;
        let path = f.0.join(location);
        let body = format!(
            "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"write","type":"function","function":{"name":"write","arguments":json!({"path":path,"content":"changed"}).to_string()}}]},"finish_reason":null}]}),
            json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}]})
        );
        let mut server = MockProvider::start(vec![
            ResponseScript::sse(body),
            ResponseScript::sse(
                "data: {\"choices\":[{\"delta\":{\"content\":\"Done\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
            ),
        ])?;
        fs::create_dir(f.0.join("additional"))?;
        let paths = f.paths(&format!(
            "writable_roots = ['{}']",
            f.0.join("additional").display()
        ))?;
        let config = fs::read_to_string(&paths.config_file)?.replace(
            "model = 'mock'",
            &format!("model = 'mock'\nbase_url = '{}'", server.base_url()),
        );
        fs::write(&paths.config_file, config)?;
        let args = f.args(&["--sandbox", sandbox, "--no-sandbox"])?;
        let Prepared {
            mut agent, session, ..
        } = prepare(
            &args,
            None,
            &paths,
            |_, _| Err(SandboxError::Unavailable),
            &mut |_| false,
        )
        .map_err(|e| io::Error::other(e.to_string()))?;
        let (sender, receiver) = mpsc::sync_channel(64);
        let report = agent.run("request".into(), Arc::new(AtomicBool::new(false)), sender)?;
        assert_eq!(report.outcome, Outcome::Completed);
        assert_eq!(report.summary.approvals.policy_denied, u64::from(denied));
        assert_eq!(path.exists(), !denied);
        assert!(!receiver.into_iter().any(|e| matches!(
            e,
            crate::agent::AgentEvent::ApprovalRequest { .. }
                | crate::agent::AgentEvent::ApprovalResult { .. }
        )));
        drop(agent);
        drop(session);
        server.shutdown()?;
    }
    Ok(())
}

// 関門: モードの変更を拒んだ後に cleanup や Agent の生成が記録を変える退行を守る。
#[test]
fn declined_normal_resume_preserves_record_bytes_and_releases_lock() -> Result<(), Box<dyn Error>> {
    let f = Fixture::new()?;
    let paths = f.paths("sandbox = 'danger-full-access'")?;
    let restricted = f.args(&["--mode", "restricted"])?;
    let Prepared {
        mut agent, session, ..
    } = prepare(&restricted, None, &paths, |_, _| Ok(()), &mut |_| false)
        .map_err(|e| io::Error::other(e.to_string()))?;
    let id = session.id().clone();
    let record = session.directory().join("session.jsonl");
    let (sender, _receiver) = mpsc::sync_channel(64);
    agent.run(
        "previous context".into(),
        Arc::new(AtomicBool::new(true)),
        sender,
    )?;
    drop(agent);
    drop(session);
    // 末尾の不完全な行も、書き手を呼ぶまでは切り詰めてはいけない。
    use std::io::Write;
    std::fs::OpenOptions::new()
        .append(true)
        .open(&record)?
        .write_all(b"{\"partial\":")?;
    let before = fs::read(&record)?;
    let mut args = f.args(&["--mode", "normal", "--resume", id.as_str()])?;
    args.entrypoint = super::super::args::Entrypoint::Tui;
    let confirmed = Cell::new(false);
    let result = prepare(
        &args,
        None,
        &paths,
        |_, _| Err(SandboxError::Unavailable),
        &mut |change| {
            assert_eq!(change.session_id, id);
            confirmed.set(true);
            false
        },
    );
    assert!(matches!(
        result,
        Err(PreparationError {
            error: StartupError::Declined,
            ..
        })
    ));
    assert!(confirmed.get());
    assert_eq!(fs::read(&record)?, before);
    drop(open_released(&paths, &id)?);
    assert_eq!(fs::read(&record)?, before);
    args.entrypoint = super::super::args::Entrypoint::Exec;
    let result = prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| {
        confirmed.set(false);
        true
    });
    let actual = result.as_ref().err().map(ToString::to_string);
    assert!(
        matches!(
            result,
            Err(PreparationError {
                error: StartupError::Config(_),
                ..
            })
        ),
        "unexpected preparation result: {actual:?}"
    );
    assert!(confirmed.get());
    assert_eq!(fs::read(&record)?, before);
    Ok(())
}

// 関門: 起動で対話の方針を never に固定する退行と、制限モードで web_fetch の確認を落とす退行を守る。
#[test]
fn interactive_preparation_uses_configured_approval_and_restricted_web_confirmation()
-> Result<(), Box<dyn Error>> {
    use crate::approval::{ApprovalAnswer, ApprovalOutcome, ApprovalRecord, Approver};
    use mock_provider::{MockProvider, ResponseScript};
    struct Decline {
        seen: Arc<std::sync::Mutex<Vec<ApprovalRecord>>>,
    }
    impl Approver for Decline {
        fn approve(&mut self, request: &ApprovalRecord) -> ApprovalAnswer {
            self.seen
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(request.clone());
            ApprovalAnswer::new(ApprovalOutcome::Denied, None)
        }
    }
    for (mode, normal, option, tool, arguments, asks) in [
        (
            "normal",
            "",
            None,
            "bash",
            serde_json::json!({"command":"printf hello"}),
            false,
        ),
        (
            "normal",
            "approval = 'untrusted'",
            None,
            "bash",
            serde_json::json!({"command":"printf hello"}),
            true,
        ),
        (
            "normal",
            "approval = 'never'",
            Some("untrusted"),
            "bash",
            serde_json::json!({"command":"printf hello"}),
            true,
        ),
        (
            "normal",
            "",
            None,
            "write",
            serde_json::json!({"path":".benitoiteh/protected", "content":"bad"}),
            true,
        ),
        (
            "restricted",
            "",
            None,
            "web_fetch",
            serde_json::json!({"url":"https://example.com/"}),
            true,
        ),
    ] {
        let f = Fixture::new()?;
        let body = format!(
            "data: {}\n\ndata: [DONE]\n\n",
            serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call","type":"function","function":{"name":tool,"arguments":arguments.to_string()}}]},"finish_reason":"tool_calls"}]})
        );
        let mut server = MockProvider::start(vec![
            ResponseScript::sse(body),
            ResponseScript::sse(
                "data: {\"choices\":[{\"delta\":{\"content\":\"Done\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
            ),
        ])?;
        let paths = f.paths(normal)?;
        let contents = fs::read_to_string(&paths.config_file)?.replace(
            "model = 'mock'",
            &format!("model = 'mock'\nbase_url = '{}'", server.base_url()),
        );
        fs::write(&paths.config_file, contents)?;
        let mut args = f.args(&["--mode", mode])?;
        args.entrypoint = super::super::args::Entrypoint::Tui;
        args.approval = option.map(|_| Approval::Untrusted);
        // OS の機能だけを差し替え、書く範囲の方針は workspace-write のままにする。
        args.no_sandbox = mode == "normal";
        let Prepared { agent, session, .. } = prepare(
            &args,
            None,
            &paths,
            |_, _| {
                if mode == "restricted" {
                    Ok(())
                } else {
                    Err(SandboxError::Unavailable)
                }
            },
            &mut |_| false,
        )
        .map_err(|error| io::Error::other(error.to_string()))?;
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut agent = agent.with_approver(Box::new(Decline {
            seen: Arc::clone(&seen),
        }));
        let (sender, _receiver) = mpsc::sync_channel(64);
        let report = agent.run("request".into(), Arc::new(AtomicBool::new(false)), sender)?;
        assert_eq!(report.outcome, Outcome::Completed);
        assert_eq!(
            seen.lock().map_err(|_| "poisoned")?.len(),
            usize::from(asks)
        );
        drop(agent);
        drop(session);
        server.shutdown()?;
    }
    Ok(())
}

// 関門: resume の記録と設定の既定値が違っても、/new が安全の方針を変えないことを起動の境界で守る。
#[test]
fn new_after_restricted_resume_preserves_mode_and_project_and_normal_preserves_policies()
-> Result<(), Box<dyn Error>> {
    for (mode, sandbox) in [
        (Mode::Restricted, Sandbox::ReadOnly),
        (Mode::Normal, Sandbox::ReadOnly),
        (Mode::Normal, Sandbox::WorkspaceWrite),
    ] {
        let f = Fixture::new()?;
        let old_root = f.0.join("old-writable");
        let alias = f.0.join("writable-alias");
        let extra_root = f.0.join("new-writable");
        for path in [&old_root, &extra_root] {
            fs::create_dir(path)?;
        }
        std::os::unix::fs::symlink(&old_root, &alias)?;
        let paths = f.paths(&format!(
            "sandbox = '{}'\napproval = 'untrusted'\nnetwork = false\nwritable_roots = [{}]",
            sandbox.name(),
            serde_json::to_string(&alias)?
        ))?;
        let mut config = fs::read_to_string(&paths.config_file)?;
        config.push_str(
            "[restricted]\nallowed_programs = []\nrelay_loopback_port = 8081\nscratch_auto_effects = ['File.Read']\n",
        );
        fs::write(&paths.config_file, config)?;
        let mut original = f.args(&[
            "--mode",
            if mode == Mode::Restricted {
                "restricted"
            } else {
                "normal"
            },
        ])?;
        original.entrypoint = super::super::args::Entrypoint::Tui;
        let mut initial = prepare(&original, None, &paths, |_, _| Ok(()), &mut |_| false)
            .map_err(|error| io::Error::other(error.to_string()))?;
        let id = initial.session.id().to_string();
        let (tx, _rx) = mpsc::sync_channel(64);
        initial
            .agent
            .run("old request".into(), Arc::new(AtomicBool::new(true)), tx)?;
        drop(initial);
        let mut resumed_args = original.clone();
        resumed_args.mode = None;
        resumed_args.project = None;
        resumed_args.resume = Some(id.clone());
        let resumed = prepare(&resumed_args, None, &paths, |_, _| Ok(()), &mut |_| false)
            .map_err(|error| io::Error::other(error.to_string()))?;
        assert_eq!(resumed.agent.status().mode, mode);
        let old_safety = resumed.agent.status().safety;
        assert_eq!(old_safety.relay_loopback_port, Some(8081));
        if mode == Mode::Normal {
            assert_eq!(old_safety.writable_roots, std::slice::from_ref(&old_root));
        } else {
            assert!(old_safety.allowed_programs.is_empty());
            assert_eq!(old_safety.scratch_auto_effects, ["File.Read"]);
        }
        // 元の起動の依頼を送らず、設定の変更のうち provider/model は読み直す。
        fs::write(
            &paths.config_file,
            format!(
                "default_mode = 'normal'\ndefault_provider = 'changed'\n[providers.changed]\nkind = 'openai-chat'\nmodel = 'new-model'\n[normal]\nsandbox = 'danger-full-access'\napproval = 'never'\nnetwork = true\nwritable_roots = [{}]\n[restricted]\nallowed_programs = ['/bin/ls']\nrelay_loopback_port = 8082\nscratch_auto_effects = ['Clock.Time']\n",
                serde_json::to_string(&extra_root)?
            ),
        )?;
        let new = prepare_new(
            &resumed_args,
            &resumed.agent.status(),
            &paths,
            |_, _| Ok(()),
        )
        .map_err(|error| io::Error::other(error.to_string()))?;
        let status = new.agent.status();
        assert_ne!(status.session_id, id);
        assert_eq!(status.mode, mode);
        assert_eq!(status.project, fs::canonicalize(f.0.join("project"))?);
        assert_eq!(status.provider, "changed");
        assert_eq!(status.model, "new-model");
        assert!(new.agent.conversation().items.is_empty());
        assert!(
            !crate::session::read_records(new.session.directory())?
                .iter()
                .any(|record| matches!(record, Record::User { .. }))
        );
        if mode == Mode::Normal {
            assert_eq!(status.sandbox, sandbox);
            assert_eq!(status.approval, Approval::Untrusted);
        }
        assert_eq!(status.safety, old_safety);
        if mode == Mode::Restricted {
            assert_eq!(
                new.agent
                    .run_network_gate()
                    .and_then(|gate| gate.loopback_port()),
                Some(8081)
            );
        }
        assert_eq!(resumed.agent.status().session_id, id);
        if mode == Mode::Normal {
            // 解決済みのパスにリンクが差し込まれたら、再検査で別の場所への拡大を拒む。
            fs::remove_dir(&old_root)?;
            std::os::unix::fs::symlink(&extra_root, &old_root)?;
            assert!(matches!(
                prepare_new(
                    &resumed_args,
                    &resumed.agent.status(),
                    &paths,
                    |_, _| Ok(())
                ),
                Err(PreparationError {
                    error: StartupError::Invalid(text::SESSION_PATH_CHANGED),
                    ..
                })
            ));
        }
    }
    Ok(())
}

// 関門: /new のとき OS の機能が使えるようになっても、外したサンドボックスの状態を勝手に替えない。
#[test]
fn new_preserves_explicitly_disabled_sandbox_without_reprobing() -> Result<(), Box<dyn Error>> {
    let f = Fixture::new()?;
    let paths = f.paths("sandbox = 'workspace-write'\napproval = 'untrusted'")?;
    let mut args = f.args(&["--no-sandbox"])?;
    args.entrypoint = super::super::args::Entrypoint::Tui;
    let old = prepare(
        &args,
        None,
        &paths,
        |_, _| Err(SandboxError::Unavailable),
        &mut |_| false,
    )
    .map_err(|error| io::Error::other(error.to_string()))?;
    assert!(old.agent.status().sandbox_disabled);
    let probed = Cell::new(false);
    let new = prepare_new(&args, &old.agent.status(), &paths, |_, _| {
        probed.set(true);
        Ok(())
    })
    .map_err(|error| io::Error::other(error.to_string()))?;
    assert!(!probed.get());
    assert!(new.agent.status().sandbox_disabled);
    assert!(new.status.sandbox_disabled);
    assert_eq!(new.agent.status().sandbox, Sandbox::WorkspaceWrite);
    Ok(())
}

// 関門: 固定した許可プログラムのすり替えを、セッションを作る前に同じ誤りで拒む。
#[test]
fn new_rejects_changed_allowed_program_path_before_creating_a_session() -> Result<(), Box<dyn Error>>
{
    let f = Fixture::new()?;
    let paths = f.paths("")?;
    let program = f.0.join("program-a");
    let other = f.0.join("program-b");
    for path in [&program, &other] {
        fs::copy(test_processor()?, path)?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    }
    let mut config = fs::read_to_string(&paths.config_file)?;
    config.push_str(&format!(
        "[restricted]\nallowed_programs = [{}]\n",
        serde_json::to_string(&program)?
    ));
    fs::write(&paths.config_file, config)?;
    let mut args = f.args(&["--mode", "restricted"])?;
    args.entrypoint = super::super::args::Entrypoint::Tui;
    let old = prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false)
        .map_err(|error| io::Error::other(error.to_string()))?;
    let count = fs::read_dir(&paths.sessions_dir)?.count();
    fs::remove_file(&program)?;
    std::os::unix::fs::symlink(&other, &program)?;
    assert!(matches!(
        prepare_new(&args, &old.agent.status(), &paths, |_, _| Ok(())),
        Err(PreparationError {
            error: StartupError::Invalid(text::SESSION_PATH_CHANGED),
            ..
        })
    ));
    assert_eq!(fs::read_dir(&paths.sessions_dir)?.count(), count);
    Ok(())
}

// 関門: モードごとの失敗の扱いと、プロジェクトの設定からの処理系のすり替えを起動の境界で守る。
#[test]
fn processor_startup_fails_closed_in_restricted_mode_and_disables_tools_in_normal_mode()
-> Result<(), Box<dyn Error>> {
    for (mode, failure) in [
        ("restricted", "sandbox"),
        ("normal", "sandbox"),
        ("restricted", "processor"),
        ("normal", "processor"),
    ] {
        let f = Fixture::new()?;
        let paths = f.paths("sandbox = 'danger-full-access'")?;
        let mut args = f.args(&["--mode", mode])?;
        if failure == "processor" {
            let config = fs::read_to_string(&paths.config_file)?.replace(
                &serde_json::to_string(&test_processor()?)?,
                &serde_json::to_string(&f.0.join("missing"))?,
            );
            fs::write(&paths.config_file, config)?;
        }
        let prepared = prepare(
            &args,
            None,
            &paths,
            |_, _| {
                if failure == "sandbox" {
                    Err(SandboxError::Unavailable)
                } else {
                    Ok(())
                }
            },
            &mut |_| false,
        );
        if mode == "restricted" {
            let error = prepared.err().ok_or("restricted startup must fail")?.error;
            if failure == "sandbox" {
                assert!(matches!(error, StartupError::Sandbox(_)), "{error}");
            } else {
                assert!(matches!(error, StartupError::Benitoite(_)), "{error}");
            }
        } else {
            let prepared = prepared.map_err(|e| e.to_string())?;
            assert!(prepared.agent.status().benitoite_path.is_none());
            assert!(
                prepared
                    .diagnostics
                    .iter()
                    .any(|line| line.contains("Benitoite tools are disabled"))
            );
        }
        // 信頼しないプロジェクトの path は使われず、利用者の処理系で起動する。
        args.mode = Some(Mode::Restricted);
        let config = fs::read_to_string(&paths.config_file)?.replace(
            &serde_json::to_string(&f.0.join("missing"))?,
            &serde_json::to_string(&test_processor()?)?,
        );
        fs::write(&paths.config_file, config)?;
        fs::create_dir(f.0.join("project/.benitoiteh"))?;
        fs::write(
            f.0.join("project/.benitoiteh/config.toml"),
            "[benitoite]\npath = '/missing-project-processor'\n",
        )?;
        let prepared = prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false)
            .map_err(|e| e.to_string())?;
        assert_eq!(
            prepared.agent.status().benitoite_path,
            Some(test_processor()?)
        );
        assert!(
            prepared
                .diagnostics
                .iter()
                .any(|line| line.contains("Ignoring project configuration"))
        );
    }
    Ok(())
}

// 関門: ヘッダの比較に錠を使う、今のセッション自身を比較する、再開時にヘッダを上書きする退行を守る。
#[test]
fn changed_processor_is_reported_in_diagnostics_and_notice_without_rewriting_resume_header()
-> Result<(), Box<dyn Error>> {
    use std::io::Write;
    let f = Fixture::new()?;
    let paths = f.paths("sandbox = 'danger-full-access'")?;
    let args = f.args(&[])?;
    let old =
        prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false).map_err(|e| e.to_string())?;
    let id = old.session.id().clone();
    let record_path = old.session.directory().join("session.jsonl");
    let original_header = fs::read_to_string(&record_path)?
        .lines()
        .next()
        .ok_or("header")?
        .to_owned();
    let copy = f.0.join("different-benitoite");
    fs::copy(test_processor()?, &copy)?;
    OpenOptions::new()
        .append(true)
        .open(&copy)?
        .write_all(b"changed executable\n")?;
    let config = fs::read_to_string(&paths.config_file)?.replace(
        &serde_json::to_string(&test_processor()?)?,
        &serde_json::to_string(&copy)?,
    );
    fs::write(&paths.config_file, config)?;
    // 直前のセッションを開いたままでも、比較にはその錠を取らない。
    let current =
        prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false).map_err(|e| e.to_string())?;
    assert!(
        current
            .diagnostics
            .iter()
            .any(|line| line.contains("executable changed"))
    );
    let same =
        prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false).map_err(|e| e.to_string())?;
    assert!(
        !same
            .diagnostics
            .iter()
            .any(|line| line.contains("executable changed"))
    );
    drop(old);
    let mut resumed_args = args;
    resumed_args.resume = Some(id.to_string());
    let mut resumed = prepare(&resumed_args, None, &paths, |_, _| Ok(()), &mut |_| false)
        .map_err(|e| e.to_string())?;
    let (sender, receiver) = mpsc::sync_channel(64);
    resumed
        .agent
        .run("request".into(), Arc::new(AtomicBool::new(true)), sender)?;
    assert!(receiver.into_iter().any(|event| matches!(event, crate::agent::AgentEvent::SessionStart { notice: Some(notice), .. } if notice.contains("executable changed") && notice.contains("0.0.15"))));
    assert_eq!(
        fs::read_to_string(record_path)?.lines().next(),
        Some(original_header.as_str())
    );
    Ok(())
}

#[test]
fn new_pins_the_verified_processor_even_when_configuration_changes() -> Result<(), Box<dyn Error>> {
    let f = Fixture::new()?;
    let paths = f.paths("sandbox = 'danger-full-access'")?;
    let args = f.args(&[])?;
    let old =
        prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false).map_err(|e| e.to_string())?;
    let config = fs::read_to_string(&paths.config_file)?.replace(
        &serde_json::to_string(&test_processor()?)?,
        "'/missing-new-processor'",
    );
    fs::write(&paths.config_file, config)?;
    let new = prepare_new(&args, &old.agent.status(), &paths, |_, _| Ok(()))
        .map_err(|e| e.to_string())?;
    assert_eq!(
        new.agent.status().benitoite_path,
        old.agent.status().benitoite_path
    );
    let header = crate::session::read_records(new.session.directory())?;
    assert!(
        matches!(header.first(), Some(Record::Header(header)) if header.benitoite.as_ref().is_some_and(|processor| processor.sha256.len() == 64))
    );
    Ok(())
}

// 関門: 共通の検証関数が正しくても、起動側が allowed_programs の検証を呼び忘れると制限が抜ける。
#[test]
fn restricted_startup_rejects_interpreter_names_after_resolving_aliases()
-> Result<(), Box<dyn Error>> {
    for name in ["python3.12", "bash", "tclsh8.5", "vim.basic", "alias"] {
        let f = Fixture::new()?;
        let paths = f.paths("")?;
        let real = f.0.join(if name == "alias" { "python3.12" } else { name });
        fs::copy(test_processor()?, &real)?;
        let path = f.0.join(name);
        if name == "alias" {
            std::os::unix::fs::symlink(&real, &path)?;
        }
        let mut config = fs::read_to_string(&paths.config_file)?;
        config.push_str(&format!(
            "[restricted]\nallowed_programs = [{}]\n",
            serde_json::to_string(&path)?
        ));
        fs::write(&paths.config_file, config)?;
        let args = f.args(&["--mode", "restricted"])?;
        assert!(matches!(
            prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false),
            Err(PreparationError {
                error: StartupError::Benitoite(benitoite::BenitoiteError::Invalid(
                    benitoite::text::BANNED_PROGRAM
                )),
                ..
            })
        ));
        assert!(!paths.sessions_dir.exists());
    }
    Ok(())
}

// 関門: 起動時に未使用だった解除の許可を /new が復活させる退行を起動の境界で守る。
#[test]
fn new_does_not_reuse_unused_no_sandbox_permission() -> Result<(), Box<dyn Error>> {
    let f = Fixture::new()?;
    let paths = f.paths("")?;
    let args = f.args(&["--no-sandbox"])?;
    let old =
        prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false).map_err(|e| e.to_string())?;
    assert!(!old.agent.status().sandbox_disabled);
    assert!(matches!(
        prepare_new(&args, &old.agent.status(), &paths, |_, _| Err(
            SandboxError::Unavailable
        )),
        Err(PreparationError {
            error: StartupError::Sandbox(SandboxError::Unavailable),
            ..
        })
    ));
    Ok(())
}

// 関門: 過去の処理系の型だけが壊れていても、現在の有効な処理系で起動できる契約を守る。
#[test]
fn unreadable_previous_processor_only_adds_a_diagnostic() -> Result<(), Box<dyn Error>> {
    let f = Fixture::new()?;
    let paths = f.paths("")?;
    let args = f.args(&[])?;
    let old =
        prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false).map_err(|e| e.to_string())?;
    let record = old.session.directory().join("session.jsonl");
    let mut header: serde_json::Value = serde_json::from_str(&fs::read_to_string(&record)?)?;
    header.as_object_mut().ok_or("header")?.insert(
        "benitoite".into(),
        serde_json::json!({"path":123,"version":false}),
    );
    fs::write(&record, format!("{header}\n"))?;
    let mut current =
        prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false).map_err(|e| e.to_string())?;
    assert_eq!(
        current.agent.status().benitoite_path,
        Some(test_processor()?)
    );
    assert_eq!(current.diagnostics.iter().filter(|line| line.contains("Could not read the previous session's benitoite identity")).count(), 1);
    let (sender, receiver) = mpsc::sync_channel(64);
    current
        .agent
        .run("request".into(), Arc::new(AtomicBool::new(true)), sender)?;
    let notice = receiver
        .into_iter()
        .find_map(|event| {
            if let crate::agent::AgentEvent::SessionStart { notice, .. } = event {
                notice
            } else {
                None
            }
        })
        .ok_or("notice")?;
    assert!(
        !notice.contains("executable changed") && !notice.contains("Could not read the previous")
    );
    Ok(())
}

// 関門: TestDirect に替える前の本番の選択を、実際の解除状態だけから確かめる。
#[test]
fn query_launcher_and_environment_follow_actual_sandbox_state() -> Result<(), Box<dyn Error>> {
    for (mode, disabled, expected) in [
        (Mode::Restricted, false, QueryLauncher::Sandboxed),
        (Mode::Normal, false, QueryLauncher::Sandboxed),
        (Mode::Normal, true, QueryLauncher::Unsandboxed),
    ] {
        let launcher = select_query_launcher(mode, disabled);
        assert_eq!(launcher, expected);
        let env = child_environment(
            [
                ("BENITOITEH_SANDBOX".into(), "inherited".into()),
                ("BENITOITEH_SANDBOX_NETWORK_DISABLED".into(), "1".into()),
                ("OPENAI_API_KEY".into(), "secret".into()),
            ],
            &Default::default(),
            &Default::default(),
            Path::new("/temporary"),
            launcher.environment_policy(),
        );
        assert!(!env.contains_key(std::ffi::OsStr::new("OPENAI_API_KEY")));
        for key in ["BENITOITEH_SANDBOX", "BENITOITEH_SANDBOX_NETWORK_DISABLED"] {
            assert_eq!(env.contains_key(std::ffi::OsStr::new(key)), !disabled);
        }
    }
    // --no-sandbox が指定されても、利用できる場合は解除状態にならない。
    let f = Fixture::new()?;
    let paths = f.paths("")?;
    let args = f.args(&["--no-sandbox"])?;
    let prepared =
        prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false).map_err(|e| e.to_string())?;
    assert_eq!(
        select_query_launcher(
            prepared.agent.status().mode,
            prepared.agent.status().sandbox_disabled
        ),
        QueryLauncher::Sandboxed
    );
    Ok(())
}

// 関門: 失敗した Skill を持つ処理系を使い続けないことを、起動時のモード分岐で守る。
#[test]
fn skill_startup_failure_stops_restricted_and_disables_normal() -> Result<(), Box<dyn Error>> {
    for failure in [
        "query",
        "attributes",
        "comment",
        "closing_tag",
        "body_limit",
    ] {
        for mode in [Mode::Restricted, Mode::Normal] {
            let error = match failure {
                "query" => benitoite::BenitoiteError::Exit {
                    stdout: Vec::new(),
                    code: Some(2),
                    stderr: Vec::new(),
                },
                "attributes" => benitoite::skill::skill_parts("---\nname: benitoite\n---\nbody")
                    .err()
                    .ok_or("invalid attributes accepted")?,
                "comment" => benitoite::skill::skill_parts(
                    "---\nname: benitoite\ndescription: desc\n---\n<!-- open",
                )
                .err()
                .ok_or("invalid comment accepted")?,
                "closing_tag" => benitoite::skill::skill_parts(
                    "---\nname: benitoite\ndescription: desc\n---\nbefore</BeNiToItE>after",
                )
                .err()
                .ok_or("closing tag accepted")?,
                "body_limit" => benitoite::skill::skill_parts(&format!(
                    "---\nname: benitoite\ndescription: desc\n---\n{}",
                    "x".repeat(262145)
                ))
                .err()
                .ok_or("oversized body accepted")?,
                _ => return Err("unknown failure".into()),
            };
            let mut diagnostics = Vec::new();
            let result =
                super::select_processor(mode, Err(StartupError::Skill(error)), &mut diagnostics);
            if mode == Mode::Restricted {
                assert!(matches!(result, Err(StartupError::Skill(_))));
            } else {
                let (processor, skill) = result.map_err(|error| error.to_string())?;
                assert!(processor.is_none() && skill.is_none());
                assert_eq!(diagnostics.len(), 1);
                assert!(
                    diagnostics
                        .first()
                        .is_some_and(|line| line.starts_with(benitoite::text::DISABLED))
                );
            }
        }
    }
    Ok(())
}

#[test]
fn prepared_skill_is_in_prompt_tools_header_and_environment_in_both_modes()
-> Result<(), Box<dyn Error>> {
    for mode in ["restricted", "normal"] {
        let f = Fixture::new()?;
        let paths = f.paths("sandbox = 'danger-full-access'")?;
        let args = f.args(&["--mode", mode])?;
        let mut prepared = prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false)
            .map_err(|error| error.to_string())?;
        let records = session::read_records(prepared.session.directory())?;
        let Some(Record::Header(header)) = records.first() else {
            return Err("missing header".into());
        };
        let processor = header.benitoite.as_ref().ok_or("missing processor")?;
        let output = std::process::Command::new(test_processor()?)
            .args(["skill", "show", "--format=json", "SKILL.md"])
            .output()?;
        assert!(output.status.success());
        let skill = benitoite::skill::SkillDocument::from_json("SKILL.md", &output.stdout)?;
        assert_eq!(
            processor.skill_content_hash.as_deref(),
            Some(skill.content_hash())
        );
        assert!(serde_json::to_value(header)?.get("skill_version").is_none());
        let (system, tools) = if mode == "restricted" {
            (
                include_str!("../../../tests/expected/system-restricted.txt"),
                include_str!("../../../tests/expected/tools-restricted.json"),
            )
        } else {
            (
                include_str!("../../../tests/expected/system-normal.txt"),
                include_str!("../../../tests/expected/tools-normal.json"),
            )
        };
        // 全文と定義の固定値への一致で、起動処理から Agent への渡し忘れを捕まえる。
        assert_eq!(
            header.system_prompt_sha256,
            crate::context::system_prompt_hash(system)
        );
        let tools: serde_json::Value = serde_json::from_str(tools)?;
        assert_eq!(
            header.tools_sha256,
            crate::context::system_prompt_hash(&serde_json::to_string(&tools)?)
        );
        let (sender, receiver) = mpsc::sync_channel(64);
        prepared
            .agent
            .run("request".into(), Arc::new(AtomicBool::new(true)), sender)?;
        let _events = receiver.into_iter().collect::<Vec<_>>();
        assert!(prepared.agent.conversation().items.iter().any(|item| matches!(item, Item::UserMessage(message) if message.parts.iter().any(|part| part.text.contains("<benitoite_version>0.0.15</benitoite_version>")))));
    }
    Ok(())
}

// 関門: 起動時の Skill の誤りにも、道具と同じ文書向けの理由を示す。
#[test]
fn skill_query_failures_use_document_wording_at_startup() -> Result<(), Box<dyn Error>> {
    for mode in [Mode::Restricted, Mode::Normal] {
        for (error, expected) in [
            (
                benitoite::BenitoiteError::OutputLimit,
                "the Skill document from benitoite exceeded 16 MiB.",
            ),
            (
                benitoite::BenitoiteError::Exit {
                    stdout: Vec::new(),
                    code: Some(2),
                    stderr: b"untrusted".to_vec(),
                },
                "benitoite exited with status 2.",
            ),
            (
                benitoite::BenitoiteError::Exit {
                    stdout: Vec::new(),
                    code: None,
                    stderr: Vec::new(),
                },
                "benitoite exited without an exit status.",
            ),
        ] {
            let mut diagnostics = Vec::new();
            let result =
                super::select_processor(mode, Err(StartupError::Skill(error)), &mut diagnostics);
            if mode == Mode::Restricted {
                assert_eq!(
                    result.err().ok_or("startup continued")?.to_string(),
                    expected
                );
            } else {
                let (processor, skill) = result.map_err(|error| error.to_string())?;
                assert!(processor.is_none() && skill.is_none());
                assert_eq!(
                    diagnostics,
                    [format!("Benitoite tools are disabled: {expected}")]
                );
            }
        }
    }
    Ok(())
}

// 関門: 構文の解釈だけでは、設定で解いたモードと実の親の検証・Agent への渡し忘れを捕まえない。
#[test]
fn project_parent_is_resolved_only_for_restricted_exec_and_used_by_the_agent()
-> Result<(), Box<dyn Error>> {
    use crate::agent::AgentEvent;
    use crate::provider::Item;
    use crate::provider::UserPartKind;
    use crate::session::Record;
    use crate::session::ResumeState;
    #[allow(dead_code, clippy::duplicate_mod)]
    #[path = "../../../tests/support/mock_provider.rs"]
    mod mock;
    use mock::{MockProvider, ResponseScript};
    let f = Fixture::new()?;
    let paths = f.paths("")?;
    fs::create_dir(f.0.join("parent"))?;
    std::os::unix::fs::symlink(f.0.join("parent"), f.0.join("alias"))?;
    for (mode, interactive, parent, reason) in [
        ("normal", false, "parent", text::PROJECT_PARENT_RESTRICTED),
        (
            "restricted",
            true,
            "parent",
            text::PROJECT_PARENT_RESTRICTED,
        ),
        (
            "restricted",
            false,
            "missing",
            text::PROJECT_PARENT_DIRECTORY,
        ),
    ] {
        let mut args = f.args(&["--mode", mode])?;
        args.entrypoint = if interactive {
            super::super::args::Entrypoint::Tui
        } else {
            super::super::args::Entrypoint::Exec
        };
        args.project_parent = Some(f.0.join(parent));
        let error = prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false)
            .err()
            .ok_or("accepted invalid parent")?;
        assert_eq!(error.to_string(), reason);
        let shown = text::startup_error(&error);
        assert_eq!(shown.matches("benitoiteh:").count(), 1, "{shown}");
        assert_eq!(shown, format!("benitoiteh: {reason}"));
        assert!(!paths.sessions_dir.exists());
    }
    let body = format!(
        "data: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"create","type":"function","function":{"name":"create_project","arguments":serde_json::json!({"path":f.0.join("parent/new")}).to_string()}}]},"finish_reason":"tool_calls"}]})
    );
    let done = format!(
        "data: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices":[{"delta":{"content":"Done"},"finish_reason":"stop"}]})
    );
    let mut server =
        MockProvider::start(vec![ResponseScript::sse(body), ResponseScript::sse(done)])?;
    let config = fs::read_to_string(&paths.config_file)?.replace(
        "kind = 'openai-chat'",
        &format!("kind = 'openai-chat'\nbase_url = '{}'", server.base_url()),
    );
    fs::write(&paths.config_file, config)?;
    let mut args = f.args(&["--mode", "restricted"])?;
    args.project_parent = Some(f.0.join("alias"));
    let mut prepared = prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false)
        .map_err(|error| error.to_string())?;
    let (sender, receiver) = mpsc::sync_channel(64);
    assert_eq!(
        prepared
            .agent
            .run("Create".into(), Arc::new(AtomicBool::new(false)), sender)?
            .outcome,
        crate::agent::Outcome::Completed
    );
    assert!(receiver.into_iter().any(|event| matches!(event, AgentEvent::ProjectDirChanged { project_dir } if project_dir == f.0.join("parent/new"))));
    assert!(f.0.join("parent/new/main.bnt").is_file());
    let records = session::read_records(prepared.session.directory())?;
    assert!(
        records
            .iter()
            .any(|r| matches!(r, Record::ProjectDirChanged { .. }))
    );
    // イベントを記録した後、環境の通知を送る前に終わっても、再開が不足分を補う。
    let record_path = prepared.session.directory().join("session.jsonl");
    let changed = records
        .iter()
        .position(|r| matches!(r, Record::ProjectDirChanged { .. }))
        .ok_or("changed")?;
    let prefix = records.get(..=changed).ok_or("prefix")?;
    let mut serialized = String::new();
    for record in prefix {
        serialized.push_str(&serde_json::to_string(record)?);
        serialized.push('\n');
    }
    fs::write(&record_path, serialized)?;
    let id = prepared.session.id().to_string();
    drop(prepared);
    args.resume = Some(id);
    args.project = None;
    let mut resumed = prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false)
        .map_err(|error| error.to_string())?;
    assert_eq!(
        ResumeState::read(resumed.session.directory())?.project_dir,
        f.0.join("parent/new")
    );
    let (sender, _receiver) = mpsc::sync_channel(64);
    resumed
        .agent
        .run("Resume".into(), Arc::new(AtomicBool::new(true)), sender)?;
    assert!(resumed.agent.conversation().items.iter().any(|item| matches!(item, Item::UserMessage(message) if message.parts.iter().any(|part| part.kind == UserPartKind::Environment && part.text.contains(&format!("<project_directory>{}</project_directory>", f.0.join("parent/new").display()))))));
    server.shutdown()?;
    Ok(())
}

// 関門: 評価の例外の口は制限モードの exec だけが受け付け、通常モードでは使い方の誤りにする
// （設計書 05-01「Options」）。
#[test]
fn relay_loopback_port_is_rejected_in_normal_mode_and_accepted_in_restricted_exec()
-> Result<(), Box<dyn Error>> {
    let f = Fixture::new()?;
    let paths = f.paths("")?;
    for (mode, expected) in [
        ("normal", Some(text::RELAY_LOOPBACK_PORT_RESTRICTED)),
        ("restricted", None),
    ] {
        let mut args = f.args(&["--mode", mode, "--relay-loopback-port", "8080"])?;
        args.entrypoint = super::super::args::Entrypoint::Exec;
        let result = prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false);
        match expected {
            Some(reason) => {
                let error = result.err().ok_or("accepted the normal-mode port")?;
                assert_eq!(error.to_string(), reason);
                let shown = text::startup_error(&error);
                assert_eq!(shown, format!("benitoiteh: {reason}"));
            }
            None => {
                let prepared = result.map_err(|error| error.to_string())?;
                assert_eq!(
                    prepared.agent.status().safety.relay_loopback_port,
                    Some(8080)
                );
                assert_eq!(
                    prepared
                        .agent
                        .run_network_gate()
                        .and_then(|gate| gate.loopback_port()),
                    Some(8080)
                );
            }
        }
    }
    Ok(())
}

// 関門: 写した記録のモードで今の安全の値を上書きする退行と、通常への変更確認を
// 誤って求める退行を、再開の準備の入口で捕まえる。LLM は呼ばない。
#[test]
fn fork_resumes_with_current_safety_and_retains_copy_if_preparation_fails()
-> Result<(), Box<dyn Error>> {
    for mode in [Mode::Restricted, Mode::Normal] {
        let f = Fixture::new()?;
        let paths = f.paths("sandbox = 'read-only'\napproval = 'untrusted'")?;
        let mut config = fs::read_to_string(&paths.config_file)?;
        config.push_str("[restricted]\nrelay_loopback_port = 8083\n");
        fs::write(&paths.config_file, config)?;
        let mut args = f.args(&["--mode", "restricted"])?;
        args.entrypoint = super::super::args::Entrypoint::Tui;
        let mut source = prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false)
            .map_err(|e| e.to_string())?;
        let (tx, _rx) = mpsc::sync_channel(64);
        source
            .agent
            .run("saved request".into(), Arc::new(AtomicBool::new(true)), tx)?;
        let (tx, _rx_second) = mpsc::sync_channel(64);
        source.agent.run(
            "/restore this request".into(),
            Arc::new(AtomicBool::new(true)),
            tx,
        )?;
        let last_request = session::read_records(source.session.directory())?
            .iter()
            .find(|record| {
                session::request_text(record).as_deref() == Some("/restore this request")
            })
            .and_then(Record::node)
            .ok_or("request node")?;
        let original = fs::read(source.session.directory().join("session.jsonl"))?;
        // 枝分けは、設定に書かれた今の値ではなく、起動時に固定した安全の値を使う。
        fs::write(
            &paths.config_file,
            fs::read_to_string(&paths.config_file)?
                .replace("relay_loopback_port = 8083", "relay_loopback_port = 8084"),
        )?;
        let mut current = source.agent.status();
        current.mode = mode;
        current.sandbox = Sandbox::ReadOnly;
        current.approval = if mode == Mode::Normal {
            Approval::Untrusted
        } else {
            Approval::OnRequest
        };
        current.safety.network = mode == Mode::Normal;
        let (copied, request) = super::prepare_fork(
            &args,
            super::ForkRequest {
                current: &current,
                session: &source.session,
                target: session::ForkTarget::Current,
            },
            &paths,
            |_, _, _| Ok(()),
            QueryLauncher::TestDirect,
            &mut |_: &TrustRequest| Some(TrustAnswer::Session(false)),
        )
        .map_err(|e| e.to_string())?;
        let status = copied.agent.status();
        assert_eq!(status.mode, current.mode);
        if mode == Mode::Normal {
            assert_eq!(status.sandbox, current.sandbox);
        }
        assert_eq!(status.approval, current.approval);
        assert_eq!(status.safety, current.safety);
        assert_eq!(status.safety.relay_loopback_port, Some(8083));
        if mode == Mode::Restricted {
            assert_eq!(
                copied
                    .agent
                    .run_network_gate()
                    .and_then(|gate| gate.loopback_port()),
                Some(8083)
            );
        }
        assert_eq!(status.project, current.project);
        assert_ne!(status.session_id, current.session_id);
        assert_eq!(status.provider, current.provider);
        assert_eq!(status.model, current.model);
        assert!(!copied.agent.conversation().items.is_empty());
        assert!(request.is_none());
        assert!(
            copied
                .diagnostics
                .iter()
                .any(|line| line.contains("Forked session")
                    && line.contains(&current.session_id)
                    && line.contains(&status.session_id))
        );
        assert!(
            !copied
                .diagnostics
                .iter()
                .any(|line| line.contains("Resuming"))
        );
        assert_eq!(
            fs::read(source.session.directory().join("session.jsonl"))?,
            original
        );
        let (before_request, restored) = super::prepare_fork(
            &args,
            super::ForkRequest {
                current: &current,
                session: &source.session,
                target: session::ForkTarget::BeforeRequest(last_request),
            },
            &paths,
            |_, _, _| Ok(()),
            QueryLauncher::TestDirect,
            &mut |_: &TrustRequest| Some(TrustAnswer::Session(false)),
        )
        .map_err(|e| e.to_string())?;
        assert_eq!(restored.as_deref(), Some("/restore this request"));
        assert_eq!(
            session::read_records(before_request.session.directory())?
                .iter()
                .filter_map(session::request_text)
                .collect::<Vec<_>>(),
            ["saved request"]
        );
        fs::write(&paths.config_file, "invalid = [")?;
        let before = session::list_sessions(&paths)?.len();
        let error = super::prepare_fork(
            &args,
            super::ForkRequest {
                current: &current,
                session: &source.session,
                target: session::ForkTarget::Current,
            },
            &paths,
            |_, _, _| Ok(()),
            QueryLauncher::TestDirect,
            &mut |_: &TrustRequest| Some(TrustAnswer::Session(false)),
        )
        .err()
        .ok_or("preparation should fail")?;
        let entries = session::list_sessions(&paths)?;
        assert_eq!(entries.len(), before + 1);
        assert!(
            entries
                .iter()
                .filter(|entry| entry.id != status.session_id)
                .any(|entry| error
                    .diagnostics
                    .iter()
                    .any(|line| line.contains(&entry.id) && line.contains("retained")))
        );
        assert_eq!(
            fs::read(source.session.directory().join("session.jsonl"))?,
            original
        );
    }
    Ok(())
}

// 関門: 過去の枝の提供者への逆戻りと、新しいキーを古い URL へ送る退行を実際の要求で守る。
#[test]
fn fork_after_returning_to_an_old_branch_keeps_the_current_destination()
-> Result<(), Box<dyn Error>> {
    use mock_provider::{MockProvider, ResponseScript};
    let response = "data: {\"choices\":[{\"delta\":{\"content\":\"Done\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
    // 古い送り先にも二回目の応答を用意し、誤送信を待ち時間ではなく受信内容で検出する。
    let mut old = MockProvider::start(vec![
        ResponseScript::sse(response),
        ResponseScript::sse(response),
    ])?;
    let mut new = MockProvider::start(vec![ResponseScript::sse(response)])?;
    let f = Fixture::new()?;
    let paths = f.paths("sandbox = 'read-only'\napproval = 'untrusted'")?;
    let config = fs::read_to_string(&paths.config_file)?;
    fs::write(
        &paths.config_file,
        format!(
            "{config}\n[providers.other]\nkind = 'openai-chat'\nmodel = 'configured-b'\nbase_url = '{}'\napi_key = {{ command = ['/bin/echo', 'old-secret'] }}\n",
            old.base_url()
        ),
    )?;
    let mut original = f.args(&[])?;
    original.entrypoint = super::super::args::Entrypoint::Tui;
    let mut first = prepare(&original, None, &paths, |_, _| Ok(()), &mut |_| false)
        .map_err(|e| e.to_string())?;
    let (events, _received) = mpsc::sync_channel(64);
    first
        .agent
        .run("A request".into(), Arc::new(AtomicBool::new(true)), events)?;
    let first_tip = session::ResumeState::read(first.session.directory())?
        .tree
        .tip;
    let mut args = original.clone();
    args.resume = Some(first.session.id().to_string());
    args.provider = Some("other".into());
    args.model = Some("model-b".into());
    drop(first);
    let mut current =
        prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false).map_err(|e| e.to_string())?;
    let (events, _received_second) = mpsc::sync_channel(64);
    let report = current
        .agent
        .run("B request".into(), Arc::new(AtomicBool::new(false)), events)?;
    assert_eq!(report.outcome, Outcome::Completed);
    let requests = old.requests()?;
    assert_eq!(requests.len(), 1);
    let request = requests.first().ok_or("missing original B request")?;
    assert_eq!(
        request.body.get("model").and_then(|v| v.as_str()),
        Some("model-b")
    );
    assert_eq!(
        request.headers.get("authorization").map(String::as_str),
        Some("Bearer old-secret")
    );
    let tip = session::ResumeState::read(current.session.directory())?
        .tree
        .tip;
    current.session.writer()?.append(&Record::Branch {
        to: first_tip,
        from: tip,
        checkpoint: None,
    })?;
    // 名前とモデルは今のセッションを引き継ぎ、URL とキーは今の設定から一緒に解く。
    fs::write(
        &paths.config_file,
        fs::read_to_string(&paths.config_file)?
            .replace(&old.base_url(), &new.base_url())
            .replace("old-secret", "new-secret")
            .replace("configured-b", "changed-default"),
    )?;
    let (mut copied, _) = super::prepare_fork(
        &original,
        super::ForkRequest {
            current: &current.agent.status(),
            session: &current.session,
            target: session::ForkTarget::Current,
        },
        &paths,
        |_, _, _| Ok(()),
        QueryLauncher::TestDirect,
        &mut |_: &TrustRequest| Some(TrustAnswer::Session(false)),
    )
    .map_err(|e| e.to_string())?;
    assert_eq!(copied.agent.status().provider, "other");
    assert_eq!(copied.agent.status().model, "model-b");
    let (events, _received_copy) = mpsc::sync_channel(64);
    let report = copied.agent.run(
        "new B request".into(),
        Arc::new(AtomicBool::new(false)),
        events,
    )?;
    assert_eq!(report.outcome, Outcome::Completed);
    assert_eq!(old.requests()?.len(), 1);
    let requests = new.requests()?;
    assert_eq!(requests.len(), 1);
    let request = requests.first().ok_or("missing forked B request")?;
    assert_eq!(
        request.body.get("model").and_then(|v| v.as_str()),
        Some("model-b")
    );
    assert_eq!(
        request.headers.get("authorization").map(String::as_str),
        Some("Bearer new-secret")
    );
    let state = session::ResumeState::read(copied.session.directory())?;
    assert_eq!(state.destination.provider, "other");
    assert_eq!(state.destination.model, "model-b");
    assert_eq!(state.destination.base_url, new.base_url());
    old.shutdown()?;
    new.shutdown()?;
    Ok(())
}

// 関門: 設定から提供者が消えたとき、既定の別の提供者へ送らず元のセッションを保つ。
#[test]
fn fork_retains_copy_when_current_provider_was_removed() -> Result<(), Box<dyn Error>> {
    let f = Fixture::new()?;
    let paths = f.paths("sandbox = 'read-only'")?;
    let mut args = f.args(&[])?;
    args.entrypoint = super::super::args::Entrypoint::Tui;
    let mut source = prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false)
        .map_err(|error| error.to_string())?;
    let (events, _received) = mpsc::sync_channel(64);
    source.agent.run(
        "source request".into(),
        Arc::new(AtomicBool::new(true)),
        events,
    )?;
    let original = fs::read(source.session.directory().join("session.jsonl"))?;
    fs::write(
        &paths.config_file,
        fs::read_to_string(&paths.config_file)?
            .replace("[providers.mock]", "[providers.replacement]")
            .replace(
                "default_provider = 'mock'",
                "default_provider = 'replacement'",
            ),
    )?;
    let error = super::prepare_fork(
        &args,
        super::ForkRequest {
            current: &source.agent.status(),
            session: &source.session,
            target: session::ForkTarget::Current,
        },
        &paths,
        |_, _, _| Ok(()),
        QueryLauncher::TestDirect,
        &mut |_: &TrustRequest| Some(TrustAnswer::Session(false)),
    )
    .err()
    .ok_or("removed provider was accepted")?;
    assert!(matches!(
        error.error,
        StartupError::Invalid(text::FORK_PROVIDER_MISSING)
    ));
    let entries = session::list_sessions(&paths)?;
    assert_eq!(entries.len(), 2);
    let copied = entries
        .iter()
        .find(|entry| entry.id != source.session.id().as_str())
        .ok_or("missing retained fork")?;
    assert!(copied.error.is_none());
    let id = copied.id.parse::<SessionId>()?;
    assert!(error.diagnostics.contains(&text::fork_retained(&id)));
    let retained = open_released(&paths, &id)?;
    assert_eq!(retained.take_resume_state()?.destination.provider, "mock");
    assert_eq!(
        copied
            .forked_from
            .as_ref()
            .map(|from| from.session.as_str()),
        Some(source.session.id().as_str())
    );
    assert_eq!(
        fs::read(source.session.directory().join("session.jsonl"))?,
        original
    );
    let (events, _received_continue) = mpsc::sync_channel(64);
    let report = source.agent.run(
        "continue source".into(),
        Arc::new(AtomicBool::new(true)),
        events,
    )?;
    assert_eq!(report.outcome, Outcome::Cancelled);
    assert_eq!(
        source.agent.status().session_id,
        source.session.id().as_str()
    );
    assert!(
        session::read_records(source.session.directory())?
            .iter()
            .any(|record| session::request_text(record).as_deref() == Some("continue source"))
    );
    Ok(())
}

// 関門: 写した Session を開き直して錠や一時領域を失う退行を、準備の入口で守る。
#[test]
fn fork_preparation_reuses_the_locked_session_and_cached_resume_state() -> Result<(), Box<dyn Error>>
{
    let f = Fixture::new()?;
    let paths = f.paths("sandbox = 'read-only'")?;
    let mut args = f.args(&[])?;
    args.entrypoint = super::super::args::Entrypoint::Tui;
    let mut source = prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false)
        .map_err(|error| error.to_string())?;
    let (events, _received) = mpsc::sync_channel(64);
    source.agent.run(
        "source request".into(),
        Arc::new(AtomicBool::new(true)),
        events,
    )?;
    let forked = source.session.fork(
        &paths,
        &source.agent.status().project,
        session::ForkTarget::Current,
    )?;
    let id = forked.session.id().clone();
    let marker = forked.session.temporary_dir().join("kept-while-preparing");
    fs::write(&marker, b"kept")?;
    let mut fixed = SessionOverrides::from(&source.agent.status());
    assert_eq!(forked.from.session, source.session.id().to_string());
    assert!(forked.request.is_none());
    fixed.forked_from = Some(forked.from);
    fixed.fork_session = Some(forked.session);
    args.resume = Some(id.to_string());
    let mut mode_change = |_: &ModeChange| false;
    let mut processor_change = |_: &ProcessorChange| false;
    let mut trust = |_: &TrustRequest| Some(TrustAnswer::Session(false));
    let prepared = super::prepare(
        &args,
        Some(&fixed),
        &paths,
        |_, _, _| {
            assert!(matches!(
                Session::open(&paths, &id),
                Err(SessionError::Locked)
            ));
            Ok(())
        },
        QueryLauncher::TestDirect,
        StartupPrompts {
            mode_change: &mut mode_change,
            processor_change: &mut processor_change,
            trust: &mut trust,
        },
    )
    .map_err(|error| error.to_string())?;
    assert_eq!(prepared.session.id(), &id);
    assert_eq!(fs::read(&marker)?, b"kept");
    assert!(prepared.agent.conversation().items.iter().any(|item| matches!(item, Item::UserMessage(message) if message.parts.iter().any(|part| part.text == "source request"))));
    assert!(prepared.session.take_resume_state().is_err());
    Ok(())
}

// 関門: 設定の parse だけでは、起動時の仲介の有無の取り違えを捕まえない。
#[test]
fn startup_creates_secret_requests_only_for_enabled_interactive_normal_sessions()
-> Result<(), Box<dyn Error>> {
    for (enabled, interactive) in [(true, true), (false, true), (true, false)] {
        let fixture = Fixture::new()?;
        let paths = fixture.paths(&format!(
            "sandbox = 'danger-full-access'\n[secrets]\naskpass = {enabled}"
        ))?;
        let mut args = fixture.args(&[])?;
        args.entrypoint = if interactive {
            super::super::args::Entrypoint::Tui
        } else {
            super::super::args::Entrypoint::Exec
        };
        let prepared = prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false)
            .map_err(|e| e.to_string())?;
        assert_eq!(
            prepared.agent.take_secret_requests().is_some(),
            enabled && interactive
        );
        let status = prepared.agent.status();
        // /new の新しい窓口は、古い画面の受け口を共有しない。
        let next = prepare_new(&args, &status, &paths, |_, _| Ok(())).map_err(|e| e.to_string())?;
        assert_eq!(
            next.agent.take_secret_requests().is_some(),
            enabled && interactive
        );
    }
    Ok(())
}

// 関門: リンクを作れない失敗を、補助が使えて入力だけ拒まれる場合と区別して診断する。
#[test]
fn startup_reports_inherited_askpass_settings_when_helper_links_cannot_be_created()
-> Result<(), Box<dyn Error>> {
    let f = Fixture::new()?;
    let paths = f.paths("sandbox = 'danger-full-access'")?;
    let mut args = f.args(&[])?;
    let prepared =
        prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false).map_err(|e| e.to_string())?;
    let id = prepared.session.id().to_string();
    let directory = crate::askpass::runtime_directory()
        .into_iter()
        .chain([paths.temporary_root.clone(), PathBuf::from("/tmp")])
        .map(|root| crate::askpass::parent_directory(&root).join(crate::askpass::helper_name(&id)))
        .find(|path| path.exists())
        .ok_or("missing helpers")?;
    drop(prepared);
    struct Remove(PathBuf);
    impl Drop for Remove {
        fn drop(&mut self) {
            let _removed = fs::remove_dir_all(&self.0);
        }
    }
    fs::create_dir(&directory)?;
    let _remove = Remove(directory.clone());
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o755))?;
    args.resume = Some(id);
    let prepared =
        prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false).map_err(|e| e.to_string())?;
    assert!(
        prepared
            .diagnostics
            .iter()
            .any(|line| line == crate::askpass::text::DISABLED
                && line.contains("inherited askpass settings will be used"))
    );
    assert!(!directory.join("benitoiteh-git-askpass").exists());
    Ok(())
}

// 関門: 設定解析後の送り先の変更を、exec が認証元を開く境界でも拒否する。
// 設定の解析だけの試験では、この独立した防御を確かめられない。
#[test]
fn chatgpt_startup_rechecks_resolved_destination_before_opening_credentials()
-> Result<(), Box<dyn Error>> {
    let fixture = Fixture::new()?;
    let paths = fixture.paths("sandbox = 'danger-full-access'")?;
    let user = UserConfig::parse(
        "default_provider='p'\n[providers.p]\nkind='openai-responses'\nmodel='m'\nauth='chatgpt'\n",
    )?;
    let mut resolved =
        user.resolve_exec(&fixture.args(&[])?, &ProjectConfig::default(), &fixture.0)?;
    for url in [
        "http://127.0.0.1:1/v1",
        "https://api.openai.com/v1/",
        "https://api.openai.com/v1?redirect=other",
        "https://other.invalid/v1",
    ] {
        resolved.destination.base_url = url.into();
        let result = chatgpt_tokens(&resolved, &paths);
        assert!(
            matches!(
                result,
                Err(StartupError::Invalid(
                    "ChatGPT authentication requires https://api.openai.com/v1."
                ))
            ),
            "unexpected result for a non-official destination"
        );
        assert!(!paths.auth_dir.exists());
    }
    resolved.destination.base_url = "https://api.openai.com/v1".into();
    assert!(matches!(
        chatgpt_tokens(&resolved, &paths),
        Err(StartupError::Invalid(text::CHATGPT_NOT_SIGNED_IN))
    ));
    resolved.auth = None;
    resolved.destination.base_url = "http://127.0.0.1:1/v1".into();
    assert!(
        chatgpt_tokens(&resolved, &paths)
            .map_err(|e| e.to_string())?
            .is_none()
    );
    Ok(())
}

#[test]
fn restricted_rejects_processor_and_allowed_programs_inside_normal_writable_roots()
-> Result<(), Box<dyn Error>> {
    let f = Fixture::new()?;
    let writable_dir = f.0.join("shared_writable");
    let processor_copy = writable_dir.join("benitoite");
    let tool_copy = writable_dir.join("allowed-tool");
    fs::create_dir(&writable_dir)?;
    fs::copy(test_processor()?, &processor_copy)?;
    fs::copy(test_processor()?, &tool_copy)?;

    // (1a) 制限モードでも normal.writable_roots 配下の allowed_programs を拒否する。
    let paths_tool = f.paths(&format!(
        "writable_roots = ['{}']\n[restricted]\nallowed_programs = ['{}']\n",
        writable_dir.display(),
        tool_copy.display(),
    ))?;
    let args = f.args(&["--mode", "restricted"])?;
    let denied_tool = prepare(&args, None, &paths_tool, |_, _| Ok(()), &mut |_| false);
    assert!(matches!(
        denied_tool,
        Err(PreparationError {
            error: StartupError::Benitoite(crate::benitoite::BenitoiteError::Invalid(
                crate::benitoite::text::INVALID_PROGRAM,
            )),
            ..
        })
    ));

    // (1b) 制限モードでも normal.writable_roots 配下の処理系を拒否する。
    let paths_proc = f.paths(&format!(
        "writable_roots = ['{}']\n",
        writable_dir.display()
    ))?;
    let config = fs::read_to_string(&paths_proc.config_file)?.replace(
        &serde_json::to_string(&test_processor()?)?,
        &serde_json::to_string(&processor_copy)?,
    );
    fs::write(&paths_proc.config_file, config)?;
    let denied_proc = prepare(&args, None, &paths_proc, |_, _| Ok(()), &mut |_| false);
    assert!(matches!(
        denied_proc,
        Err(PreparationError {
            error: StartupError::Benitoite(crate::benitoite::BenitoiteError::Invalid(
                crate::benitoite::text::INVALID_PROGRAM,
            )),
            ..
        })
    ));
    Ok(())
}

#[test]
fn restricted_changed_processor_denies_noninteractive_and_requires_confirmation()
-> Result<(), Box<dyn Error>> {
    use std::io::Write;
    let f = Fixture::new()?;
    let copy = f.0.join("custom-benitoite");
    fs::copy(test_processor()?, &copy)?;
    let paths = f.paths("")?;
    let config = fs::read_to_string(&paths.config_file)?.replace(
        &serde_json::to_string(&test_processor()?)?,
        &serde_json::to_string(&copy)?,
    );
    fs::write(&paths.config_file, config)?;
    let mut args = f.args(&["--mode", "restricted"])?;
    let first =
        prepare(&args, None, &paths, |_, _| Ok(()), &mut |_| false).map_err(|e| e.to_string())?;
    drop(first);

    OpenOptions::new()
        .append(true)
        .open(&copy)?
        .write_all(b"changed executable\n")?;

    // 非対話 exec では確認できないため起動を拒む。
    args.entrypoint = super::super::args::Entrypoint::Exec;
    let mut mode_change = |_: &ModeChange| false;
    let mut proc_accept = |_: &ProcessorChange| true;
    let mut trust_none = |_: &TrustRequest| Some(TrustAnswer::Session(false));
    let denied_exec = super::prepare(
        &args,
        None,
        &paths,
        |_, _, _| Ok(()),
        QueryLauncher::TestDirect,
        StartupPrompts {
            mode_change: &mut mode_change,
            processor_change: &mut proc_accept,
            trust: &mut trust_none,
        },
    );
    let Err(failure) = denied_exec else {
        return Err("expected noninteractive restricted exec to fail".into());
    };
    assert!(matches!(
        failure.error,
        StartupError::Invalid(text::PROCESSOR_CHANGED)
    ));
    assert!(
        failure
            .diagnostics
            .iter()
            .any(|line| line.contains("executable changed"))
    );

    // 対話起動では確認を求め、拒否すると ProcessorDeclined で止める。
    args.entrypoint = super::super::args::Entrypoint::Tui;
    let mut seen_change = None;
    let mut proc_decline = |change: &ProcessorChange| {
        seen_change = Some((
            change.path.clone(),
            change.previous_sha256.clone(),
            change.current_sha256.clone(),
        ));
        false
    };
    let declined = super::prepare(
        &args,
        None,
        &paths,
        |_, _, _| Ok(()),
        QueryLauncher::TestDirect,
        StartupPrompts {
            mode_change: &mut mode_change,
            processor_change: &mut proc_decline,
            trust: &mut trust_none,
        },
    );
    assert!(matches!(
        declined,
        Err(PreparationError {
            error: StartupError::ProcessorDeclined,
            ..
        })
    ));
    let (changed_path, old_hash, new_hash) = seen_change.ok_or("missing callback invocation")?;
    assert_eq!(changed_path, copy);
    assert_ne!(old_hash, new_hash);

    // 対話で確認に同意した場合は診断付きで継続する。
    let confirmed = super::prepare(
        &args,
        None,
        &paths,
        |_, _, _| Ok(()),
        QueryLauncher::TestDirect,
        StartupPrompts {
            mode_change: &mut mode_change,
            processor_change: &mut proc_accept,
            trust: &mut trust_none,
        },
    )
    .map_err(|e| e.to_string())?;
    assert!(
        confirmed
            .diagnostics
            .iter()
            .any(|line| line.contains("executable changed"))
    );
    Ok(())
}

// 作成時の関門: `Entrypoint::Acp` が 5 つの準備方針（起動時の確認なし、実行時の承認の方針、
// 事前許可オプション、通信中継の確認接続、askpass 無効）を独立に適用する契約を守る。
// 既存の TUI/exec のテストは `interactive` の二択しか通らないため、ACP の組み合わせの退行を捕まえない。
#[test]
fn acp_preparation_separates_five_policies_and_connects_network_prompts()
-> Result<(), Box<dyn Error>> {
    use std::io::Write;
    let f = Fixture::new()?;
    let copy = f.0.join("acp-benitoite");
    fs::copy(test_processor()?, &copy)?;
    let paths = f.paths(
        "sandbox = 'workspace-write'\nnetwork = 'proxy'\napproval = 'on-request'\n[secrets]\naskpass = true\n",
    )?;
    let config = fs::read_to_string(&paths.config_file)?.replace(
        &serde_json::to_string(&test_processor()?)?,
        &serde_json::to_string(&copy)?,
    );
    fs::write(&paths.config_file, config)?;
    let project = f.0.join("project");
    let parent = f.0.join("parent");
    fs::create_dir(&parent)?;

    // 1. 通常モードの ACP: `askpass` は無効（ソケット受け口なし）だが、通信中継の確認は有効で
    // `Agent::connect_network_prompts` で任意の受け手から接続できる。
    let mut normal_acp = ExecArgs::parse_acp(["--mode", "normal"])?;
    normal_acp.project = Some(project.clone());
    let prepared = prepare(&normal_acp, None, &paths, |_, _| Ok(()), &mut |_| false)
        .map_err(|e| e.to_string())?;
    assert_eq!(prepared.agent.status().approval, Approval::OnRequest);
    assert!(prepared.agent.take_secret_requests().is_none());
    let (prompts_tx, _prompts_rx) = mpsc::channel();
    let woke = Arc::new(AtomicBool::new(false));
    let woke_clone = Arc::clone(&woke);
    prepared.agent.connect_network_prompts(
        prompts_tx,
        Some(Arc::new(move || {
            woke_clone.store(true, Ordering::Release);
        })),
    );
    // `--approval never` の通常モード ACP では承認方針が Never になる。
    let mut normal_never = ExecArgs::parse_acp(["--mode", "normal", "--approval", "never"])?;
    normal_never.project = Some(project.clone());
    let prepared_never = prepare(&normal_never, None, &paths, |_, _| Ok(()), &mut |_| false)
        .map_err(|e| e.to_string())?;
    assert_eq!(prepared_never.agent.status().approval, Approval::Never);
    drop(prepared);
    drop(prepared_never);

    // 2. 制限モードの ACP: 事前許可オプション（--allow・--allow-agents-write・--project-parent・--ephemeral）
    // を受理し、既定の承認方針は OnRequest、`--approval never` では Never になる。
    let mut restricted_acp = ExecArgs::parse_acp([
        "--mode",
        "restricted",
        "--allow",
        "File.Read",
        "--allow-agents-write",
        "--project-parent",
        parent.to_str().ok_or("parent")?,
    ])?;
    restricted_acp.project = Some(project.clone());
    let first = prepare(&restricted_acp, None, &paths, |_, _| Ok(()), &mut |_| false)
        .map_err(|e| e.to_string())?;
    assert_eq!(first.agent.status().approval, Approval::OnRequest);
    // 制限モードの門にも確認の口がつながる。尋ねる門では、実行の中継に届いた未許可の
    // 名前について確認が届く（設計書 03-02「Network relay」）。
    let send_connect =
        |gate: &Arc<crate::sandbox::proxy::NetworkGate>,
         prompts: &mpsc::Receiver<crate::approval::ApprovalPrompt>,
         answer: Option<crate::approval::ApprovalOutcome>|
         -> Result<(String, Option<crate::approval::ApprovalRecord>), Box<dyn Error>> {
            use std::io::{Read, Write};
            let run = Arc::new(crate::sandbox::proxy::ProxyRun::new(
                Arc::clone(gate),
                "benitoite_run main.bnt".into(),
                f.0.join("project"),
            ));
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
            let port = listener.local_addr()?.port();
            let server = crate::sandbox::proxy::serve(vec![listener], Arc::clone(&run))?;
            let client = thread::spawn(move || -> std::io::Result<String> {
                let mut stream = std::net::TcpStream::connect(("127.0.0.1", port))?;
                stream.set_read_timeout(Some(Duration::from_secs(10)))?;
                stream.write_all(b"CONNECT unknown.example:443 HTTP/1.1\r\n\r\n")?;
                stream.shutdown(std::net::Shutdown::Write)?;
                let mut response = String::new();
                stream.read_to_string(&mut response)?;
                Ok(response)
            });
            let expect_prompt = answer.is_some();
            let asked = match answer {
                Some(outcome) => {
                    let prompt = prompts.recv_timeout(Duration::from_secs(10))?;
                    assert_eq!(prompt.request.kind, crate::approval::ApprovalKind::Network);
                    assert_eq!(
                        prompt.request.facts.domain.as_deref(),
                        Some("unknown.example")
                    );
                    assert!(prompt.request.facts.restricted_network);
                    prompt
                        .reply
                        .send(crate::approval::ApprovalAnswer::new(outcome, None))?;
                    Some(prompt.request)
                }
                None => None,
            };
            let response = client.join().map_err(|_| "client")??;
            drop(server);
            if !expect_prompt {
                assert!(
                    prompts.try_recv().is_err(),
                    "the gate asked although --approval never"
                );
            }
            Ok((response, asked))
        };
    let gate = Arc::clone(
        first
            .agent
            .run_network_gate()
            .ok_or("restricted network gate")?,
    );
    assert!(gate.is_restricted());
    let (prompts_tx, prompts_rx) = mpsc::channel();
    first.agent.connect_network_prompts(prompts_tx, None);
    let (response, asked) = send_connect(
        &gate,
        &prompts_rx,
        Some(crate::approval::ApprovalOutcome::Denied),
    )?;
    assert!(response.starts_with("HTTP/1.1 403"), "{response}");
    assert!(
        asked.is_some_and(|request| request.summary.contains("Allow the script")),
        "the restricted gate did not ask with the script summary"
    );
    let session_id = first.session.id().clone();
    drop(first);

    let mut restricted_never =
        ExecArgs::parse_acp(["--mode", "restricted", "--approval", "never", "--ephemeral"])?;
    restricted_never.project = Some(project.clone());
    let ephemeral = prepare(&restricted_never, None, &paths, |_, _| Ok(()), &mut |_| {
        false
    })
    .map_err(|e| e.to_string())?;
    assert_eq!(ephemeral.agent.status().approval, Approval::Never);
    // `--approval never` の門は尋ねない。口をつないでも、実行の中継は未許可の名前を
    // 確認なしに断る（設計書 03-02「Network relay」、05-03）。
    let (prompts_tx, prompts_rx) = mpsc::channel();
    ephemeral.agent.connect_network_prompts(prompts_tx, None);
    let gate = Arc::clone(
        ephemeral
            .agent
            .run_network_gate()
            .ok_or("restricted network gate")?,
    );
    assert!(gate.is_restricted());
    let (response, asked) = send_connect(&gate, &prompts_rx, None)?;
    assert!(response.starts_with("HTTP/1.1 403"), "{response}");
    assert!(asked.is_none(), "the gate asked although --approval never");
    drop(ephemeral);

    // 3. 起動・再開時の確認: 制限→通常への再開は ACP でも拒まれる（確認コールバックは呼ばれない）。
    let mut resume_normal = ExecArgs::parse_acp(["--mode", "normal"])?;
    resume_normal.project = Some(project.clone());
    resume_normal.resume = Some(session_id.to_string());
    let mode_called = Cell::new(false);
    let resumed = prepare(&resume_normal, None, &paths, |_, _| Ok(()), &mut |_| {
        mode_called.set(true);
        true
    });
    assert!(matches!(
        resumed,
        Err(PreparationError {
            error: StartupError::Config(_),
            ..
        })
    ));
    assert!(!mode_called.get());

    // 4. 制限モードで処理系の SHA-256 が変わると、ACP でも確認せずに拒む。
    OpenOptions::new()
        .append(true)
        .open(&copy)?
        .write_all(b"acp changed\n")?;
    let mut proc_called = false;
    let mut mode_cb = |_: &ModeChange| false;
    let mut proc_cb = |_: &ProcessorChange| {
        proc_called = true;
        true
    };
    let mut trust_cb = |_: &TrustRequest| Some(TrustAnswer::Session(false));
    let changed = super::prepare(
        &restricted_acp,
        None,
        &paths,
        |_, _, _| Ok(()),
        QueryLauncher::TestDirect,
        StartupPrompts {
            mode_change: &mut mode_cb,
            processor_change: &mut proc_cb,
            trust: &mut trust_cb,
        },
    );
    assert!(matches!(
        changed,
        Err(PreparationError {
            error: StartupError::Invalid(text::PROCESSOR_CHANGED),
            ..
        })
    ));
    assert!(!proc_called);
    Ok(())
}
