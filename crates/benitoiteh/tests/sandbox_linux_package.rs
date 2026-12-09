//! Linux の段の場所の見え方で、`benitoite_package_update` が本物の `package.bnt` を変えず、
//! 確認の後にだけ書き、根のほかの項目と秘密を守ることを確かめる（設計書 03-02、07-01）。
//!
//! 本物の bubblewrap と Landlock を使う。aarch64 のコンテナのカーネルは Landlock を持たないので、
//! x86_64 でだけ走らせる（実装プラン 00-common「検査」）。

#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

#[path = "support/artifacts.rs"]
mod artifacts;
#[path = "support/processor.rs"]
mod processor;

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant, SystemTime};

use benitoiteh::benitoite::RunContext;
use benitoiteh::config::paths::DataPaths;
use benitoiteh::config::writable::WritableLocations;
use benitoiteh::config::{Mode, child_environment};
use benitoiteh::safe_fs::ScopeRoot;
use benitoiteh::sandbox::{
    DEFAULT_BUBBLEWRAP, PolicyConfig, ProgramAccess, SandboxCommand, SandboxPolicy, SandboxStdin,
};
use benitoiteh::session::SessionId;
use benitoiteh::tools::{ApprovalStatus, Invocation, ToolContext, ToolSet, exclude::ExcludeRules};
use serde_json::json;
use sha2::{Digest, Sha256};

type TestResult = Result<(), Box<dyn Error>>;

struct Fixture {
    root: PathBuf,
    project: PathBuf,
    temporary: PathBuf,
    scratch: PathBuf,
    placeholders: PathBuf,
    spill: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _removed = fs::remove_dir_all(&self.root);
    }
}

impl Fixture {
    fn new() -> Result<Self, Box<dyn Error>> {
        let root = std::env::temp_dir().join(format!(
            "bh-linux-package-{}",
            SessionId::generate(SystemTime::now())?
        ));
        fs::create_dir(&root)?;
        let root = fs::canonicalize(root)?;
        let project = root.join("project");
        let temporary = root.join("tmp");
        let state = root.join("state/benitoiteh");
        let scratch = state.join("sessions/session/sandbox");
        let placeholders = state.join("placeholders");
        let spill = state.join("spill");
        fs::create_dir(&project)?;
        fs::DirBuilder::new().mode(0o700).create(&temporary)?;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(root.join("config/benitoiteh"))?;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&scratch)?;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&placeholders)?;
        fs::DirBuilder::new().mode(0o700).create(&spill)?;
        Ok(Self {
            root,
            project,
            temporary,
            scratch,
            placeholders,
            spill,
        })
    }

    fn paths(&self) -> Result<DataPaths, Box<dyn Error>> {
        Ok(DataPaths::from_values(
            Some(&self.root),
            Some(&self.root.join("config")),
            Some(&self.root.join("state")),
            Some(&self.root.join("tmp")),
        )?)
    }

    fn context(&self, processor: PathBuf) -> Result<ToolContext, Box<dyn Error>> {
        // 制限モードの方針は、起動するプログラムの実のパスを要する。起動するプログラムの
        // パスを、ここで実のパスに直す。
        let processor = fs::canonicalize(processor)?;
        let paths = self.paths()?;
        let project = ScopeRoot::open(&self.project)?;
        let temporary = ScopeRoot::open(&self.temporary)?;
        let spill = ScopeRoot::open(&self.spill)?;
        let exclude = ExcludeRules::new(
            project.real_path(),
            &paths,
            spill.real_path(),
            &Default::default(),
            &Default::default(),
        )?;
        let helper = fs::canonicalize(env!("CARGO_BIN_EXE_benitoiteh"))?;
        let locations = WritableLocations {
            project: project.real_path().to_path_buf(),
            temporary: temporary.real_path().to_path_buf(),
            additional: Vec::new(),
        };
        let env = child_environment(
            [(OsString::from("PATH"), OsString::from("/usr/bin:/bin"))],
            &BTreeSet::new(),
            &Default::default(),
            &locations.temporary,
            Some(("restricted", false)),
        );
        let run = RunContext {
            scratch_auto_effects: BTreeSet::new(),
            test_timeout: Duration::from_secs(60),
            processor,
            helper,
            bubblewrap: PathBuf::from(benitoiteh::sandbox::DEFAULT_BUBBLEWRAP),
            scratch: self.scratch.clone(),
            placeholders: self.placeholders.clone(),
            env,
            locations,
            denied_candidates: vec![fs::canonicalize(&paths.data_dir)?],
            allowed_programs: Vec::new(),
            network: std::sync::Arc::new(benitoiteh::sandbox::proxy::NetworkGate::restricted(
                Default::default(),
                false,
                None,
            )),
        };
        Ok(
            ToolContext::new(Mode::Restricted, project, temporary, spill, exclude)
                .with_run_context(run),
        )
    }

    /// 根の中の依存と、根の外の `../shared` の依存を持つプロジェクトを書く。
    fn write_project(&self, outside: bool) -> Result<(), Box<dyn Error>> {
        fs::create_dir_all(self.project.join("deps/words"))?;
        fs::write(
            self.project.join("deps/words/package.bnt"),
            "language \"0.0.15\"\n\npackage Words\nend package\n",
        )?;
        fs::write(
            self.project.join("deps/words/Value.bnt"),
            "import Benitoite.Unofficial.IO.File\n\npublic function read() -> Unit uses File.Read\n  ()\nend function\n",
        )?;
        let (package, main) = if outside {
            let shared = self.root.join("shared");
            fs::create_dir_all(&shared)?;
            fs::write(
                shared.join("package.bnt"),
                "language \"0.0.15\"\n\npackage Shared\nend package\n",
            )?;
            fs::write(
                shared.join("Value.bnt"),
                "import Benitoite.Unofficial.IO.File\n\npublic function read() -> Unit uses File.Read\n  ()\nend function\n",
            )?;
            (
                "language \"0.0.15\"\n\ndependency Text\n  path \"deps/words\"\nend dependency\n\ndependency Shared\n  path \"../shared\"\nend dependency\n".to_owned(),
                "import Benitoite.Unofficial.IO.File\nimport Text.Value\nimport Shared.Value as SharedValue\n\nfunction main() -> Unit uses File.Read\n  Value.read()\n  SharedValue.read()\nend function\n".to_owned(),
            )
        } else {
            (
                "language \"0.0.15\"\n\ndependency Text\n  path \"deps/words\"\nend dependency\n".to_owned(),
                "import Benitoite.Unofficial.IO.File\nimport Text.Value\n\nfunction main() -> Unit uses File.Read\n  Value.read()\nend function\n".to_owned(),
            )
        };
        fs::write(self.project.join("package.bnt"), package)?;
        fs::write(self.project.join("main.bnt"), main)?;
        Ok(())
    }

    fn package(&self) -> Vec<u8> {
        fs::read(self.project.join("package.bnt")).unwrap_or_default()
    }

    fn stage_count(&self) -> Result<usize, Box<dyn Error>> {
        Ok(fs::read_dir(&self.scratch)?
            .collect::<Result<Vec<_>, _>>()?
            .len())
    }
}

#[derive(Debug, Eq, PartialEq)]
struct Snapshot {
    entries: BTreeMap<OsString, (u32, u64)>,
    modified: (i64, i64),
    contents: BTreeMap<OsString, [u8; 32]>,
}

fn snapshot(root: &Path) -> Result<Snapshot, Box<dyn Error>> {
    let directory = fs::metadata(root)?;
    let mut entries = BTreeMap::new();
    let mut contents = BTreeMap::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let metadata = fs::symlink_metadata(entry.path())?;
        entries.insert(
            entry.file_name(),
            (metadata.mode() & 0o170000, metadata.ino()),
        );
        if metadata.is_file() {
            let mut hasher = Sha256::new();
            hasher.update(fs::read(entry.path())?);
            contents.insert(entry.file_name(), hasher.finalize().into());
        }
    }
    Ok(Snapshot {
        entries,
        modified: (directory.mtime(), directory.mtime_nsec()),
        contents,
    })
}

fn run_tool(
    tools: &ToolSet,
    context: &ToolContext,
    approval: ApprovalStatus,
) -> Result<benitoiteh::tools::ToolOutput, Box<dyn Error>> {
    run_tool_with_alias(tools, context, approval, Some("Text"))
}

fn run_tool_with_alias(
    tools: &ToolSet,
    context: &ToolContext,
    approval: ApprovalStatus,
    alias: Option<&str>,
) -> Result<benitoiteh::tools::ToolOutput, Box<dyn Error>> {
    let call = tools.validate(
        "benitoite_package_update",
        match alias {
            Some(alias) => json!({ "alias": alias }),
            None => json!({}),
        },
    )?;
    let cancelled = AtomicBool::new(false);
    let confirmed = BTreeMap::new();
    let domains = BTreeSet::new();
    Ok(tools.execute_validated(
        context,
        &call,
        approval,
        Invocation {
            call_id: "package",
            cancelled: &cancelled,
            confirmed_effects: &confirmed,
            call_approved_effects: None,
            session_domains: &domains,
        },
    ))
}

fn assert_package_updated(fixture: &Fixture) -> Result<(), Box<dyn Error>> {
    let after = fixture.package();
    assert!(
        after.windows(7).any(|window| window == b"sha256:"),
        "{}",
        String::from_utf8_lossy(&after)
    );
    assert!(
        after.windows(8).any(|window| window == b"effects "),
        "{}",
        String::from_utf8_lossy(&after)
    );
    Ok(())
}

/// 処理系の代わりに起動する静的な探査。動的リンクの bash は Landlock の下で起動できない。
fn probe_processor() -> Result<PathBuf, Box<dyn Error>> {
    let path = artifacts::artifact("sandbox-probe")?;
    if !path.is_file() {
        return Err(format!(
            "Missing {}; run cargo build -p sandbox-probe for this target",
            path.display()
        )
        .into());
    }
    Ok(path)
}

/// 探査が読む手順のファイルを、根の中に書く。
fn write_steps(project: &Path, steps: &[String]) -> Result<(), Box<dyn Error>> {
    fs::write(
        project.join(".probe-steps"),
        format!("{}\n", steps.join("\n")),
    )?;
    Ok(())
}

/// 探査が書いた結果の印を読む。
fn marker(markers: &Path, name: &str) -> Result<String, Box<dyn Error>> {
    fs::read_to_string(markers.join(name)).map_err(|error| format!("marker {name}: {error}").into())
}

// 関門: 下見の間に本物の根の一覧・inode・更新の時刻が変わらず、確認の後だけ package.bnt が変わる。
#[test]
fn preview_leaves_the_real_root_unchanged_and_approval_writes_only_package_bnt() -> TestResult {
    let fixture = Fixture::new()?;
    fixture.write_project(false)?;
    let processor = processor::benitoite()?;
    let context = fixture.context(processor)?;
    let tools = ToolSet::new(Mode::Restricted);
    let before = snapshot(&fixture.project)?;
    let package_before = fixture.package();
    let preview = run_tool(&tools, &context, ApprovalStatus::Unapproved)?;
    assert!(preview.approval.is_some(), "{}", preview.text);
    assert_eq!(snapshot(&fixture.project)?, before, "the real root changed");
    assert_eq!(fixture.package(), package_before);
    assert_eq!(fixture.stage_count()?, 0, "the stage was left behind");
    let written = run_tool(&tools, &context, ApprovalStatus::Approved)?;
    assert!(!written.is_error, "{}", written.text);
    assert_package_updated(&fixture)?;
    let after = snapshot(&fixture.project)?;
    for (name, digest) in &before.contents {
        if name == "package.bnt" {
            continue;
        }
        assert_eq!(after.contents.get(name), Some(digest), "{name:?}");
    }
    Ok(())
}

// 関門: 根の下 2 段目の秘密を読めず、.git は読めるが書けず、根のほかの項目にも書けない。
#[test]
fn the_preview_view_hides_secrets_and_keeps_the_root_read_only() -> TestResult {
    let fixture = Fixture::new()?;
    fixture.write_project(false)?;
    fs::create_dir(fixture.project.join("sub"))?;
    fs::write(fixture.project.join("sub/.env"), "SECRET=1\n")?;
    fs::write(fixture.project.join("sub/visible"), "visible\n")?;
    fs::create_dir(fixture.project.join(".git"))?;
    fs::write(fixture.project.join(".git/config"), "[core]\n")?;
    let markers = fixture.temporary.join("markers");
    fs::create_dir(&markers)?;
    let root = fixture.project.clone();
    let steps = vec![
        format!(
            "write\t{}\t{}",
            root.join("probe").display(),
            markers.join("probe").display()
        ),
        format!(
            "read\t{}\t{}",
            root.join("sub/.env").display(),
            markers.join("secret").display()
        ),
        format!(
            "read\t{}\t{}",
            root.join("sub/visible").display(),
            markers.join("sub-visible").display()
        ),
        format!(
            "read\t{}\t{}",
            root.join(".git/config").display(),
            markers.join("git-read").display()
        ),
        format!(
            "write\t{}\t{}",
            root.join(".git/written").display(),
            markers.join("git-write").display()
        ),
        format!(
            "write\t{}\t{}",
            root.join("main.bnt").display(),
            markers.join("main-write").display()
        ),
        format!(
            "write\t{}\t{}",
            markers.join("permitted").display(),
            markers.join("permitted-ok").display()
        ),
    ];
    write_steps(&fixture.project, &steps)?;
    let context = fixture.context(probe_processor()?)?;
    let tools = ToolSet::new(Mode::Restricted);
    let package = fixture.package();
    let main = fs::read(fixture.project.join("main.bnt"))?;
    let _ = run_tool(&tools, &context, ApprovalStatus::Unapproved)?;
    assert_eq!(marker(&markers, "probe")?, "ok");
    assert_eq!(marker(&markers, "permitted-ok")?, "ok");
    assert_eq!(marker(&markers, "git-read")?, "ok");
    assert_eq!(marker(&markers, "sub-visible")?, "ok");
    let secret = marker(&markers, "secret")?;
    assert!(
        secret.starts_with("error:") && secret != "error:NotFound",
        "the secret was not denied, or sub was not overlaid: {secret}"
    );
    for name in ["git-write", "main-write"] {
        let result = marker(&markers, name)?;
        assert!(
            result.starts_with("error:"),
            "{name} was possible in the preview view: {result}"
        );
    }
    // S を根に重ねているので、根の直下に新しい通常のファイルを作れる。本物の根には残らない。
    assert!(
        !fixture.project.join("probe").exists(),
        "a new file was created in the real project root"
    );
    assert!(
        !fixture.project.join(".git/written").exists(),
        "the real .git gained a file"
    );
    assert_eq!(fs::read(fixture.project.join("main.bnt"))?, main);
    assert_eq!(fixture.package(), package);
    assert_eq!(fixture.stage_count()?, 0, "the stage was left behind");
    Ok(())
}

enum PackageForm {
    Language,
    Dependency,
    Empty,
}

// 関門: 依存を main.bnt に書いたプロジェクトは、EBUSY の経路でも同じ文で断る。
#[test]
fn dependencies_in_main_bnt_are_refused_with_the_same_message() -> TestResult {
    for form in [
        PackageForm::Language,
        PackageForm::Dependency,
        PackageForm::Empty,
    ] {
        let fixture = Fixture::new()?;
        fixture.write_project(false)?;
        let main = "language \"0.0.15\"\ndependency Text\n  path \"deps/words\"\nend dependency\n\nimport Benitoite.Unofficial.IO.File\nimport Text.Value\n\nfunction main() -> Unit uses File.Read\n  Value.read()\nend function\n";
        fs::write(fixture.project.join("main.bnt"), main)?;
        match form {
            PackageForm::Language => {
                fs::write(fixture.project.join("package.bnt"), "language \"0.0.15\"\n")?;
            }
            PackageForm::Dependency => {
                fs::write(
                    fixture.project.join("package.bnt"),
                    "dependency Text\n  path \"deps/words\"\nend dependency\n",
                )?;
            }
            PackageForm::Empty => {
                fs::write(fixture.project.join("package.bnt"), "")?;
            }
        }
        let processor = processor::benitoite()?;
        let context = fixture.context(processor)?;
        let tools = ToolSet::new(Mode::Restricted);
        let package = fixture.package();
        let preview = run_tool(&tools, &context, ApprovalStatus::Unapproved)?;
        assert!(preview.is_error, "{}", preview.text);
        assert!(
            preview
                .text
                .contains("move `language` and `dependency` into package.bnt"),
            "{}",
            preview.text
        );
        assert!(preview.approval.is_none());
        assert_eq!(fixture.package(), package);
        let mut names = fs::read_dir(&fixture.project)?
            .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
            .collect::<Result<Vec<_>, _>>()?;
        names.sort();
        assert!(
            names
                .iter()
                .all(|name| !name.starts_with(".main.bnt.package-")),
            "{names:?}"
        );
        assert_eq!(fixture.stage_count()?, 0, "the stage was left behind");
    }
    Ok(())
}

// 関門: 根の直下のシンボリックリンクの項目があっても、見え方を組み立てて更新できる。
#[test]
fn symlinked_root_entries_are_reproduced_in_the_preview() -> TestResult {
    let fixture = Fixture::new()?;
    fixture.write_project(false)?;
    symlink(
        "deps/words/Value.bnt",
        fixture.project.join("relative-link"),
    )?;
    symlink(
        fixture.project.join("main.bnt"),
        fixture.project.join("absolute-link"),
    )?;
    let processor = processor::benitoite()?;
    let context = fixture.context(processor)?;
    let tools = ToolSet::new(Mode::Restricted);
    let preview = run_tool(&tools, &context, ApprovalStatus::Unapproved)?;
    assert!(preview.approval.is_some(), "{}", preview.text);
    let written = run_tool(&tools, &context, ApprovalStatus::Approved)?;
    assert!(!written.is_error, "{}", written.text);
    assert_package_updated(&fixture)?;
    Ok(())
}

// 関門: 時間切れで止めても、段の場所 S を残さず、本物を変えない。
#[test]
fn timeout_leaves_no_stage_and_no_real_write() -> TestResult {
    let fixture = Fixture::new()?;
    fixture.write_project(false)?;
    let markers = fixture.temporary.join("markers");
    fs::create_dir(&markers)?;
    let steps = vec![
        format!("temp\t{}", markers.join("temporary").display()),
        "wait\t120000".to_owned(),
    ];
    write_steps(&fixture.project, &steps)?;
    let context = fixture.context(probe_processor()?)?;
    let tools = ToolSet::new(Mode::Restricted);
    let package = fixture.package();
    let preview = run_tool(&tools, &context, ApprovalStatus::Unapproved)?;
    assert!(preview.is_error, "{}", preview.text);
    assert_eq!(preview.processor_launches, 1);
    assert!(preview.approval.is_none());
    assert!(
        preview.text.contains("exceeded the 30-second limit"),
        "{}",
        preview.text
    );
    assert_eq!(fixture.package(), package);
    assert_eq!(marker(&markers, "temporary")?, "ok");
    let names = fs::read_dir(&fixture.project)?
        .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
        .collect::<Result<Vec<_>, _>>()?;
    assert!(
        names
            .iter()
            .all(|name| !name.starts_with(".package.bnt.package-")),
        "{names:?}"
    );
    assert_eq!(fixture.stage_count()?, 0, "the stage was left behind");
    Ok(())
}

// 関門: 根の外の path 依存と根の中の依存を更新でき、書いた後の検査が E0919 を出さない。
#[test]
fn path_dependencies_inside_and_outside_the_root_update_and_check() -> TestResult {
    let fixture = Fixture::new()?;
    fixture.write_project(true)?;
    let processor = processor::benitoite()?;
    let context = fixture.context(processor.clone())?;
    let tools = ToolSet::new(Mode::Restricted);
    // 別名を省くとハッシュを持つ依存だけを更新するので、二つの依存を別名で順に更新する。
    for alias in [Some("Text"), Some("Shared")] {
        let preview = run_tool_with_alias(&tools, &context, ApprovalStatus::Unapproved, alias)?;
        assert!(preview.approval.is_some(), "{}", preview.text);
        let written = run_tool_with_alias(&tools, &context, ApprovalStatus::Approved, alias)?;
        assert!(!written.is_error, "{}", written.text);
    }
    assert_package_updated(&fixture)?;
    let after = fixture.package();
    let text = String::from_utf8(after)?;
    // package.bnt の hash の欄は、値のハッシュを引用符で囲む（処理系の UPDATED の行とは形が違う）。
    assert_eq!(text.matches("hash \"sha256:").count(), 2, "{text}");
    let output = Command::new(processor)
        .args(["check", "--diagnostics=json"])
        .arg(&fixture.project)
        .current_dir(&fixture.project)
        .output()?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "exit={:?}\n{stderr}",
        output.status
    );
    assert!(
        !stderr.contains("\"code\":\"E0919\""),
        "exit={:?}\n{stderr}",
        output.status
    );
    Ok(())
}

// 関門: 段の場所の根には、通常のファイルの作成だけを許し、FIFO などの作成は Landlock が拒む。
#[test]
fn the_stage_root_denies_fifo_creation() -> TestResult {
    let fixture = Fixture::new()?;
    fixture.write_project(false)?;
    let stage = fixture.root.join("stage");
    fs::DirBuilder::new().mode(0o700).create(&stage)?;
    fs::write(stage.join("package.bnt"), b"language \"0.0.15\"\n")?;
    let markers = fixture.temporary.join("markers");
    fs::create_dir(&markers)?;
    let root = fixture.project.clone();
    let steps = vec![
        format!(
            "write\t{}\t{}",
            root.join("probe").display(),
            markers.join("probe").display()
        ),
        format!(
            "mkfifo\t{}\t{}",
            root.join("fifo").display(),
            markers.join("fifo").display()
        ),
    ];
    write_steps(&fixture.project, &steps)?;
    let probe = probe_processor()?;
    let mut config = PolicyConfig::new(vec![fixture.temporary.clone()]);
    config.programs = ProgramAccess::Only(vec![probe.clone()]);
    config.replaceable_file = Some(fixture.project.join("package.bnt"));
    let policy = SandboxPolicy::new(config)?;
    let fifo = fixture.project.join("fifo");
    let command = SandboxCommand {
        policy,
        program: probe,
        args: vec![OsString::from("package")],
        cwd: fixture.project.clone(),
        env: BTreeMap::new(),
        stdin: SandboxStdin::Null,
    };
    let helper = fs::canonicalize(env!("CARGO_BIN_EXE_benitoiteh"))?;
    let output = command
        .prepare_with_bubblewrap_and_stage(
            Path::new(DEFAULT_BUBBLEWRAP),
            &helper,
            &fixture.scratch,
            &fixture.placeholders,
            Some(&stage),
        )?
        .output()?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "the probe did not finish: {:?}: {stderr}",
        output.status
    );
    assert!(
        !stderr.contains("Sandbox setup failed"),
        "the sandbox did not start: {stderr}"
    );
    assert!(
        stage.join("probe").is_file(),
        "the program did not run in the staged root: {stderr}"
    );
    assert_eq!(marker(&markers, "probe")?, "ok");
    assert!(!fifo.exists(), "the real project gained a FIFO");
    assert!(!stage.join("fifo").exists(), "the stage gained a FIFO");
    assert_eq!(marker(&markers, "fifo")?, "error:PermissionDenied");
    Ok(())
}

// 関門: 読み取りだけで重ねた既存の FIFO は、見え方の中から書き込みで開ける。設計者が受け入れた
// 振る舞いを固定する（塞ぐ形は入れない）。
#[test]
fn an_existing_fifo_can_be_opened_for_write_in_the_preview() -> TestResult {
    let fixture = Fixture::new()?;
    fixture.write_project(false)?;
    fs::create_dir(fixture.project.join("sub"))?;
    let fifo = fixture.project.join("sub/fifo");
    rustix::fs::mkfifoat(
        rustix::fs::CWD,
        &fifo,
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
    )?;
    // 書き込みで開くときに相手が要る。読み取りの記述子を先に開いておく。
    let _reader = rustix::fs::open(
        &fifo,
        rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NONBLOCK | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )?;
    let markers = fixture.temporary.join("markers");
    fs::create_dir(&markers)?;
    let root = fixture.project.clone();
    let steps = vec![
        format!(
            "open-write\t{}\t{}",
            root.join("sub/fifo").display(),
            markers.join("fifo").display()
        ),
        format!(
            "write\t{}\t{}",
            root.join("probe").display(),
            markers.join("probe").display()
        ),
    ];
    write_steps(&fixture.project, &steps)?;
    let context = fixture.context(probe_processor()?)?;
    let tools = ToolSet::new(Mode::Restricted);
    let package = fixture.package();
    let started = Instant::now();
    let result = run_tool(&tools, &context, ApprovalStatus::Unapproved)?;
    let elapsed = started.elapsed();
    eprintln!("an_existing_fifo_can_be_opened_for_write_in_the_preview: {elapsed:?}");
    assert!(result.is_error, "{}", result.text);
    assert_eq!(marker(&markers, "probe")?, "ok");
    let fifo_result = marker(&markers, "fifo")?;
    assert_eq!(
        fifo_result, "ok",
        "the existing FIFO could not be opened for write (the accepted behavior is that it is writable): {fifo_result}: {}",
        result.text
    );
    assert!(
        !fixture.project.join("probe").exists(),
        "a new file was created in the real project root"
    );
    assert_eq!(fixture.package(), package);
    assert_eq!(fixture.stage_count()?, 0, "the stage was left behind");
    Ok(())
}

// 関門: 根の直下の項目が多いときも、項目を落とさずに重ね、重ねた項目を読み、S に書ける。
#[test]
fn many_root_entries_are_all_overlaid() -> TestResult {
    let fixture = Fixture::new()?;
    fixture.write_project(false)?;
    for index in 0..1000 {
        fs::write(
            fixture.project.join(format!("entry-{index:04}")),
            format!("{index}\n"),
        )?;
    }
    let markers = fixture.temporary.join("markers");
    fs::create_dir(&markers)?;
    let root = fixture.project.clone();
    let steps = vec![
        format!(
            "read-content\t{}\t{}",
            root.join("entry-0999").display(),
            markers.join("read").display()
        ),
        format!(
            "write\t{}\t{}",
            root.join("probe").display(),
            markers.join("probe").display()
        ),
    ];
    write_steps(&fixture.project, &steps)?;
    let context = fixture.context(probe_processor()?)?;
    let tools = ToolSet::new(Mode::Restricted);
    let started = Instant::now();
    let preview = run_tool(&tools, &context, ApprovalStatus::Unapproved)?;
    let elapsed = started.elapsed();
    eprintln!("many_root_entries_are_all_overlaid: count=1000 elapsed={elapsed:?}");
    assert!(preview.is_error, "{}", preview.text);
    assert_eq!(
        marker(&markers, "read")?,
        "999\n",
        "entry-0999 was not readable in the preview"
    );
    assert_eq!(marker(&markers, "probe")?, "ok");
    assert!(
        !fixture.project.join("probe").exists(),
        "a new file was created in the real project root"
    );
    assert_eq!(fixture.stage_count()?, 0, "the stage was left behind");
    Ok(())
}

// 関門: 30 秒の上限より少ない項目の数で、下見が通ることを確かめ、所要時間を記録する。
#[test]
fn many_root_entries_below_the_timeout_are_previewed() -> TestResult {
    for count in [250_usize, 500, 1000] {
        let fixture = Fixture::new()?;
        fixture.write_project(false)?;
        for index in 0..count {
            fs::write(
                fixture.project.join(format!("entry-{index:04}")),
                format!("{index}\n"),
            )?;
        }
        let processor = processor::benitoite()?;
        let context = fixture.context(processor)?;
        let tools = ToolSet::new(Mode::Restricted);
        let started = Instant::now();
        let preview = run_tool(&tools, &context, ApprovalStatus::Unapproved)?;
        let elapsed = started.elapsed();
        eprintln!(
            "many_root_entries_below_the_timeout_are_previewed: count={count} elapsed={elapsed:?}"
        );
        assert!(
            !preview.is_error,
            "count={count} elapsed={elapsed:?}: {}",
            preview.text
        );
        assert!(
            preview.approval.is_some(),
            "count={count} elapsed={elapsed:?}: {}",
            preview.text
        );
        assert_eq!(
            fixture.stage_count()?,
            0,
            "count={count}: the stage was left behind"
        );
    }
    Ok(())
}

// 関門: 根の直下の項目が多いときも、項目を落とさずに更新できる。
#[test]
fn many_root_entries_can_be_updated() -> TestResult {
    let fixture = Fixture::new()?;
    fixture.write_project(false)?;
    for index in 0..1000 {
        fs::write(
            fixture.project.join(format!("entry-{index:04}")),
            format!("{index}\n"),
        )?;
    }
    let processor = processor::benitoite()?;
    let context = fixture.context(processor)?;
    let tools = ToolSet::new(Mode::Restricted);
    let started = Instant::now();
    let preview = run_tool(&tools, &context, ApprovalStatus::Unapproved)?;
    let elapsed = started.elapsed();
    eprintln!("many_root_entries_can_be_updated: {elapsed:?}");
    assert!(preview.approval.is_some(), "{}", preview.text);
    let written = run_tool(&tools, &context, ApprovalStatus::Approved)?;
    assert!(!written.is_error, "{}", written.text);
    assert_package_updated(&fixture)?;
    Ok(())
}
