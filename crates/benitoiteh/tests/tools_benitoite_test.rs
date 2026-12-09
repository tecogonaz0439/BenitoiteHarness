//! テストの対象の解決、報告、確認の単位を実行器の境界で確かめる（設計書 01-03、03-03）。
#[allow(dead_code)]
#[path = "support/benitoite_run.rs"]
mod fixture;
#[allow(dead_code)]
mod support;
use benitoiteh::{
    approval::{self, ApprovalKind},
    tools::{ApprovalStatus, Invocation, ToolOutput, ToolSet},
};
use fixture::*;
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, sync::atomic::AtomicBool};
const TEST: &str = "import Benitoite.Assert\n@test(\"example\")\nfunction example() -> Unit uses Assert.Check\n Assert.equal(actual: 1, expected: 1)\nend function\n";

// 関門: Skill のディレクトリを test の対象にしたときも、絶対パスと確認の事実を保つ。
#[test]
fn loaded_skill_test_directory_is_checked_before_requesting_confirmation() -> TestResult {
    let f = Fixture::with_user_skill(TEST)?;
    let directory = f.paths.home.join(".agents/skills/sample");
    let output = call(&f, json!({"paths":[directory]}), false);
    let request = output.approval.as_ref().ok_or(format!("{output:?}"))?;
    assert_eq!(request.facts.targets, std::slice::from_ref(&directory));
    assert_eq!(request.facts.unread_imports, 0);
    assert_eq!(
        request.summary,
        format!("Run tests in {} with effects: none", directory.display())
    );
    Ok(())
}
fn call(f: &Fixture, args: Value, approved: bool) -> ToolOutput {
    let stop = AtomicBool::new(false);
    let call = match f.tools.validate("benitoite_test", args) {
        Ok(c) => c,
        Err(e) => return ToolOutput::error(e.to_string()),
    };
    f.tools.execute_validated(
        &f.context,
        &call,
        if approved {
            ApprovalStatus::Approved
        } else {
            ApprovalStatus::Unapproved
        },
        Invocation {
            call_id: "test",
            cancelled: &stop,
            confirmed_effects: &f.confirmed,
            call_approved_effects: None,
            session_domains: &BTreeSet::new(),
        },
    )
}
// 関門: 指定順の事実と並べ替えた確認の単位を混同せず、検査の誤りと追加した権限を実行前に断る。
#[test]
fn targets_are_canonical_deduplicated_and_confirmed_as_an_unordered_set() -> TestResult {
    let mut f = Fixture::new()?;
    fs::create_dir(f.project.join("tests"))?;
    fs::write(f.project.join("a.bnt"), TEST)?;
    fs::write(f.project.join("tests/b.bnt"), TEST)?;
    std::os::unix::fs::symlink("a.bnt", f.project.join("alias.bnt"))?;
    let first = call(
        &f,
        json!({"paths":["tests","a.bnt","alias.bnt","tests"]}),
        false,
    );
    let request = first
        .approval
        .as_ref()
        .ok_or(format!("request: {first:?}"))?;
    assert_eq!(request.kind, ApprovalKind::TestEffects);
    assert_eq!(
        request.facts.targets,
        vec![f.project.join("tests"), f.project.join("a.bnt")]
    );
    assert!(request.facts.effects.is_empty() && !request.facts.sources.is_empty());
    assert!(request.facts.restricted.is_none());
    assert_eq!(
        request.summary,
        "Run tests in tests, a.bnt with effects: none"
    );
    assert_eq!(
        approval::user_denial_message(request.kind, &request.facts, &f.project, Some("wait")),
        "The user declined to run tests in tests, a.bnt with effects: none. Ask the user how to proceed, or change the tests.\nMessage from the user: wait"
    );
    f.confirm(&first)?;
    let reordered = call(&f, json!({"paths":["a.bnt","tests"]}), false);
    assert!(reordered.approval.is_none(), "{reordered:?}");
    // 順序だけが同じでも別の組には確認を引き継がない。
    assert!(
        call(&f, json!({"paths":["a.bnt"]}), false)
            .approval
            .is_some()
    );
    let changed = TEST
        .replace("uses Assert.Check", "uses Assert.Check, File.Write")
        .replace(
            "import Benitoite.Assert",
            "import Benitoite.Assert\nimport Benitoite.Unofficial.IO.File",
        );
    fs::write(f.project.join("a.bnt"), changed)?;
    let denied = call(&f, json!({"paths":["a.bnt","tests"]}), true);
    assert!(
        denied.is_error
            && denied.text.starts_with("The script changed")
            && denied.processor_launches == 1,
        "{denied:?}"
    );
    let ask = call(&f, json!({"paths":["a.bnt","tests"]}), false);
    assert!(
        ask.approval
            .as_ref()
            .is_some_and(|a| a.facts.added_effects == ["File.Write"]),
        "{ask:?}"
    );
    fs::write(
        f.project.join("bad.bnt"),
        "@test\nfunction broken() -> Unit\n UNKNOWN\nend function",
    )?;
    let bad = call(&f, json!({"paths":["a.bnt","bad.bnt"]}), false);
    assert!(
        bad.is_error
            && bad.approval.is_none()
            && bad.processor_launches == 1
            && bad.text.contains("error["),
        "{bad:?}"
    );
    Ok(())
}

// 関門: テストの報告からも、前の確認を含む書き込み・通信・起動の範囲を欠かさず示す。
#[test]
fn test_restricted_facts_cover_current_and_previously_confirmed_effects() -> TestResult {
    use benitoiteh::{benitoite::Effect, sandbox::RestrictedNetwork, tools::ConfirmKey};
    let mut f = Fixture::new()?;
    f.sandbox()?;
    let run = f.context.run.as_mut().ok_or("run context")?;
    run.allowed_programs = vec!["/usr/bin/sort".into()];
    let processor = run.processor.clone();
    for (uses, write, network, programs) in [
        ("", false, RestrictedNetwork::None, false),
        (", Log", false, RestrictedNetwork::None, false),
        (", File.Write", true, RestrictedNetwork::None, false),
        (", Http.Connect", false, RestrictedNetwork::Relay, false),
        (", Http.Listen", false, RestrictedNetwork::AllIp, false),
        (
            ", Http.Connect,Http.Listen",
            false,
            RestrictedNetwork::AllIp,
            false,
        ),
        (", Process.Run", false, RestrictedNetwork::None, true),
        (", Console.Write", true, RestrictedNetwork::Relay, true),
    ] {
        fs::write(
            f.project.join("scope.bnt"),
            format!(
                "import Benitoite.Unofficial.IO.File\nimport Benitoite.Unofficial.Network.Http\nimport Benitoite.Unofficial.IO.Process\nimport Benitoite.Unofficial.IO.Console\n{}",
                TEST.replace("uses Assert.Check", &format!("uses Assert.Check{uses}"))
            ),
        )?;
        f.confirmed.clear();
        if uses == ", Console.Write" {
            f.confirmed.insert(
                ConfirmKey::Test(vec![f.project.join("scope.bnt")]),
                [Effect::FileWrite, Effect::HttpConnect, Effect::ProcessRun]
                    .into_iter()
                    .collect(),
            );
        }
        let output = call(&f, json!({"paths":["scope.bnt"]}), false);
        let facts = &output.approval.as_ref().ok_or(format!("{output:?}"))?.facts;
        let restricted = facts.restricted.as_ref().ok_or("restricted facts")?;
        let mut writable = Vec::new();
        if write {
            writable.push(f.project.clone());
        }
        writable.push(f.session.temporary_dir().into());
        assert_eq!(restricted.writable, writable, "{uses}");
        assert_eq!(restricted.network, network, "{uses}");
        assert_eq!(restricted.process_run, programs, "{uses}");
        let mut expected_programs = vec![processor.clone()];
        if programs {
            expected_programs.push("/usr/bin/sort".into());
        }
        assert_eq!(restricted.programs, expected_programs, "{uses}");
        assert!(!facts.effects.iter().any(|name| name == "Assert.Check"));
    }
    Ok(())
}
// 関門: 多すぎる対象、拡張子、範囲外の拒否を報告の起動より前に守る。
#[test]
fn paths_are_bounded_readable_test_files_or_directories_and_tool_is_restricted() -> TestResult {
    let f = Fixture::new()?;
    fs::write(f.project.join("plain.txt"), TEST)?;
    fs::write(f.project.join("a.bnt"), TEST)?;
    fs::write(f.project.join(".env.bnt"), TEST)?;
    fs::write(f.root.join("outside.bnt"), TEST)?;
    for args in [
        json!({"paths":[]}),
        json!({"paths":vec!["a.bnt";101]}),
        json!({"paths":["plain.txt"]}),
        json!({"paths":["../outside.bnt"]}),
        json!({"paths":[".env.bnt"]}),
        json!({"paths":["."] ,"timeout":1}),
    ] {
        let out = call(&f, args, false);
        assert!(
            out.is_error && out.approval.is_none() && out.processor_launches == 0,
            "{out:?}"
        );
    }
    for set in [
        ToolSet::new(benitoiteh::config::Mode::Normal),
        ToolSet::without_benitoite(benitoiteh::config::Mode::Restricted),
    ] {
        assert!(
            set.validate("benitoite_test", json!({"paths":["."]}))
                .is_err()
        );
    }
    Ok(())
}

// 関門: 読める入口の値へ除外モジュールの秘密が移っても、毎回その取り込みを確認する。
#[test]
fn excluded_imports_always_require_confirmation_for_both_scripts_and_tests() -> TestResult {
    let mut f = Fixture::new()?;
    fs::create_dir(f.project.join("Secrets"))?;
    fs::write(
        f.project.join("Secrets/Keys.bnt"),
        "public function token() -> String\n return \"SECRET_IMPORT\"\nend function\n",
    )?;
    fs::write(
        f.project.join("main.bnt"),
        "import Secrets.Keys\nfunction main() -> Result[Unit, String]\n return Result.Error(Keys.token())\nend function\n",
    )?;
    fs::write(
        f.project.join("test.bnt"),
        "import Secrets.Keys\nimport Benitoite.Assert\n@test\nfunction example() -> Unit uses Assert.Check\n Assert.equal(actual: Keys.token(), expected: \"\")\nend function\n",
    )?;
    f.exclude(&["Secrets/**"])?;
    assert!(
        f.tools
            .execute(&f.context, "read", json!({"path":"Secrets/Keys.bnt"}))
            .is_error
    );
    let stop = AtomicBool::new(false);
    for tests in [false, true] {
        let first = if tests {
            call(&f, json!({"paths":["test.bnt"]}), false)
        } else {
            f.call(json!({"path":"main.bnt"}), false, "run", &stop)
        };
        let request = first.approval.as_ref().ok_or(format!("{first:?}"))?;
        assert_eq!(request.facts.unread_imports, 1, "{request:?}");
        assert!(!request.summary.contains("Secrets") && !first.text.contains("SECRET_IMPORT"));
        f.confirm(&first)?;
        let again = if tests {
            call(&f, json!({"paths":["test.bnt"]}), false)
        } else {
            f.call(json!({"path":"main.bnt"}), false, "again", &stop)
        };
        assert!(
            again
                .approval
                .as_ref()
                .is_some_and(|r| r.facts.unread_imports == 1),
            "{again:?}"
        );
    }
    Ok(())
}

// 関門: 同じ名前の読める囮を置いても、本物の処理系が実のパスで報告する除いたソースを
// 読まないソースとして数え、秘密を確認の事実に載せない。
#[test]
fn readable_decoy_never_hides_unread_imports_in_real_reports() -> TestResult {
    for nested_package in [true, false] {
        let mut f = Fixture::new()?;
        support::import_decoy::prepare(&f.project, nested_package)?;
        f.exclude(&["t5/Secret/**"])?;
        let output = call(&f, json!({"paths":["t5"]}), false);
        let request = output.approval.as_ref().ok_or(format!("{output:?}"))?;
        assert!(
            request
                .facts
                .sources
                .iter()
                .any(|source| source.display_path.ends_with("t5/Secret/Keys.bnt")),
            "{nested_package}: {request:?}"
        );
        assert_eq!(
            request.facts.unread_imports, 1,
            "{nested_package}: {request:?}"
        );
        assert_eq!(output.processor_launches, 1);
        assert!(!output.text.contains("SECRET_HASH_COLLISION"));
        f.confirm(&output)?;
        let again = call(&f, json!({"paths":["t5"]}), false);
        assert!(
            again
                .approval
                .as_ref()
                .is_some_and(|r| r.facts.unread_imports == 1),
            "{again:?}"
        );
    }
    Ok(())
}

// 関門: ディレクトリの package.bnt の上限を示さないと、既定と違う値が画面から抜ける。
#[test]
fn directory_package_limits_are_shown_once_per_distinct_value() -> TestResult {
    use benitoiteh::benitoite::limits::{LimitKind, fact_lines};
    let f = Fixture::new()?;
    fs::create_dir(f.project.join("tests"))?;
    fs::write(
        f.project.join("tests/package.bnt"),
        "language \"0.0.15\"\nlimits\n  max-call-stack \"2GiB\"\n  wasm-memory \"4GiB\"\nend limits\n",
    )?;
    fs::write(f.project.join("tests/a.bnt"), TEST)?;
    fs::write(f.project.join("tests/b.bnt"), TEST)?;
    let output = call(&f, json!({"paths":["tests"]}), false);
    let facts = &output.approval.as_ref().ok_or(format!("{output:?}"))?.facts;
    assert_eq!(facts.limits.len(), 2, "{facts:?}");
    for limits in &facts.limits {
        assert_eq!(
            limits.field(LimitKind::WasmMemory).measure(),
            Some(4 * 1024 * 1024 * 1024)
        );
        assert_eq!(
            limits.field(LimitKind::MaxCallStack).measure(),
            Some(2 * 1024 * 1024 * 1024)
        );
    }
    let lines = fact_lines(&facts.limits, true);
    assert_eq!(
        lines,
        [
            "max-call-stack 2GiB (package.bnt; default 1GiB) (2 of 2 targets)",
            "wasm-memory 4GiB (package.bnt; default 64MiB) (2 of 2 targets)",
        ]
    );
    assert!(lines.iter().all(|line| !line.starts_with("+ ")));
    Ok(())
}

// 関門: 未読の取り込み 1 件で確認した後、件数が変わらなければ、承認の要求と実行で
// 呼び出し ID が違っても実行の手前まで進む。確認の単位（対象と入口の形）で印を引く。
#[test]
fn approved_test_with_unread_one_runs_when_the_count_is_unchanged() -> TestResult {
    let mut f = Fixture::new()?;
    fs::create_dir(f.project.join("Secrets"))?;
    fs::write(
        f.project.join("Secrets/Keys.bnt"),
        "public function token() -> String\n return \"SECRET_IMPORT\"\nend function\n",
    )?;
    fs::write(
        f.project.join("test.bnt"),
        "import Secrets.Keys\nimport Benitoite.Assert\n@test\nfunction example() -> Unit uses Assert.Check\n Assert.equal(actual: Keys.token(), expected: \"\")\nend function\n",
    )?;
    f.exclude(&["Secrets/**"])?;
    let stop = AtomicBool::new(false);
    let first = call(&f, json!({"paths":["test.bnt"]}), false);
    assert_eq!(
        first
            .approval
            .as_ref()
            .ok_or("approval")?
            .facts
            .unread_imports,
        1,
        "{first:?}"
    );
    f.confirm(&first)?;
    let call = f
        .tools
        .validate("benitoite_test", json!({"paths":["test.bnt"]}))?;
    let out = f.tools.execute_validated(
        &f.context,
        &call,
        ApprovalStatus::Approved,
        Invocation {
            call_id: "approved",
            cancelled: &stop,
            confirmed_effects: &f.confirmed,
            call_approved_effects: None,
            session_domains: &BTreeSet::new(),
        },
    );
    assert!(
        out.text.contains("execution context is unavailable")
            && !out.text.contains("changed after the approval"),
        "{out:?}"
    );
    Ok(())
}
