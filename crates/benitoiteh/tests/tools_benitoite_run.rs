//! 実行前の道具の引数、報告、確認の境界を確かめる（設計書 01-03、04-01）。
#[allow(dead_code)]
#[path = "support/benitoite_run.rs"]
mod fixture;
#[allow(dead_code)]
mod support;
use benitoiteh::approval::{self, ApprovalKind, ConfirmedEffects};
use benitoiteh::benitoite::{Effect, diagnostics};
use benitoiteh::sandbox::RestrictedNetwork;
use benitoiteh::tools::{ApprovalStatus, ConfirmKey, Invocation, ToolSet};
use fixture::*;
use serde_json::json;
use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

// 関門: 実の取り込み先を Skill の根で読めないと、読める兄弟まで毎回の確認になる。
#[test]
fn loaded_skill_scripts_and_sibling_imports_are_readable_for_confirmation() -> TestResult {
    let f = Fixture::with_user_skill(
        "import Helper\nfunction main() -> Unit\n Helper.value()\nend function\n",
    )?;
    let directory = f.paths.home.join(".agents/skills/sample");
    fs::write(
        directory.join("Helper.bnt"),
        "public function value() -> Unit\n return ()\nend function\n",
    )?;
    let output = f.call(
        json!({"path":directory.join("main.bnt")}),
        false,
        "skill",
        &AtomicBool::new(false),
    );
    let request = output.approval.as_ref().ok_or(format!("{output:?}"))?;
    assert_eq!(request.facts.unread_imports, 0, "{request:?}");
    assert_eq!(request.facts.targets, [directory.join("main.bnt")]);
    assert_eq!(
        request.summary,
        format!(
            "Run {} with effects: none",
            directory.join("main.bnt").display()
        )
    );
    assert!(request.facts.sources.len() >= 2);
    Ok(())
}

// 関門: 実際の check --report の警告、パス解決、検査の誤りを実行器の境界で守る。
#[test]
fn inspection_precedes_confirmation_and_rejects_bad_paths_reports_and_changes() -> TestResult {
    let mut f = Fixture::new()?;
    let stop = AtomicBool::new(false);
    fs::write(f.project.join("-pure.bnt"), PURE)?;
    fs::write(f.project.join("text.txt"), PURE)?;
    fs::write(
        f.project.join("bad.bnt"),
        "function main() -> Unit\n return UNKNOWN\nend function",
    )?;
    for args in [
        json!({"path":"text.txt"}),
        json!({"path":"-pure.bnt","timeout":0}),
        json!({"path":"-pure.bnt","timeout":601}),
        json!({"path":"../outside.bnt"}),
        json!({"path":"-pure.bnt","approved":true}),
    ] {
        let output = f.call(args, false, "invalid", &stop);
        assert!(
            output.is_error && output.approval.is_none() && output.processor_launches == 0,
            "{output:?}"
        );
    }
    let bad = f.call(json!({"path":"bad.bnt"}), false, "bad", &stop);
    assert!(
        bad.is_error && bad.text.contains("E0301") && bad.processor_launches == 1,
        "{bad:?}"
    );
    let first = f.call(json!({"path":"-pure.bnt"}), false, "first", &stop);
    let request = first.approval.as_ref().ok_or("request")?;
    assert_eq!(request.kind, ApprovalKind::Effects);
    assert!(request.facts.effects.is_empty() && request.facts.added_effects.is_empty());
    assert!(request.facts.restricted.is_none());
    assert!(
        serde_json::to_value(&request.facts)?
            .get("restricted")
            .is_none()
    );
    assert!(!request.facts.sources.is_empty());
    assert_eq!(request.summary, "Run -pure.bnt with effects: none");
    assert_eq!(
        approval::user_denial_message(request.kind, &request.facts, &f.project, Some("wait")),
        "The user declined to run -pure.bnt with effects: none. Ask the user how to proceed, or change the script.\nMessage from the user: wait"
    );
    f.confirm(&first)?;
    let expanded = "import Benitoite.Unofficial.IO.Console\nfunction main() -> Unit uses Console.Write\n Console.write(\"hello\")\nend function\n";
    fs::write(f.project.join("-pure.bnt"), expanded)?;
    let changed = f.call(json!({"path":"-pure.bnt"}), true, "changed", &stop);
    assert!(
        changed.is_error
            && changed.text.starts_with("The script changed")
            && changed.processor_launches == 1,
        "{changed:?}"
    );
    let ask = f.call(json!({"path":"-pure.bnt"}), false, "ask", &stop);
    let facts = &ask.approval.as_ref().ok_or("new request")?.facts;
    assert_eq!(facts.effects, ["Console.Write"]);
    assert_eq!(facts.added_effects, ["Console.Write"]);
    f.confirm(&ask)?;
    let key = ConfirmKey::Run {
        path: f.project.join("-pure.bnt"),
        entry_form: benitoiteh::benitoite::report::EntryForm::SingleFile,
    };
    assert!(
        f.confirmed
            .get(&key)
            .is_some_and(|e| e.contains(&Effect::ConsoleWrite))
    );
    // 警告は run 側で一度だけ示すので、要求にもエラーにも混ぜない。
    fs::write(
        f.project.join("warning.bnt"),
        "function main() -> Unit\n bind x <- 1 div 0\n return ()\nend function",
    )?;
    let warning = f.call(json!({"path":"warning.bnt"}), false, "warning", &stop);
    assert!(
        !warning.text.contains("warning[") && warning.approval.is_some(),
        "{warning:?}"
    );
    assert!(
        ToolSet::new(benitoiteh::config::Mode::Normal)
            .validate("benitoite_run", json!({"path":"x.bnt"}))
            .is_err()
    );
    assert!(
        ToolSet::without_benitoite(benitoiteh::config::Mode::Restricted)
            .validate("benitoite_run", json!({"path":"x.bnt"}))
            .is_err()
    );
    let same = f.call(json!({"path":"-pure.bnt"}), false, "same", &stop);
    assert!(same.approval.is_none(), "{same:?}");
    fs::write(
        f.project.join("shell.bnt"),
        "import Benitoite.Unofficial.IO.Process\nfunction main() -> Unit uses Process.Run\n bind _ <- Process.shell(\"true\")\nend function\n",
    )?;
    let shell = f.call(json!({"path":"shell.bnt"}), false, "shell", &stop);
    assert!(
        shell
            .approval
            .as_ref()
            .is_some_and(|r| r.facts.shell_reference && r.facts.effects == ["Process.Run"]),
        "{shell:?}"
    );
    Ok(())
}

// 関門: 実行前の確認が、再検査で使いうる和の権限より狭い範囲を示す退行を守る。
#[test]
fn restricted_facts_cover_current_and_previously_confirmed_effects() -> TestResult {
    let mut f = Fixture::new()?;
    f.sandbox()?;
    let run = f.context.run.as_mut().ok_or("run context")?;
    run.allowed_programs = vec!["/usr/bin/sort".into()];
    let processor = run.processor.clone();
    let stop = AtomicBool::new(false);
    for (uses, write, network, programs, previous_connect) in [
        ("", false, RestrictedNetwork::None, false, false),
        ("Log", false, RestrictedNetwork::None, false, false),
        (
            "file-level Log",
            false,
            RestrictedNetwork::None,
            false,
            false,
        ),
        ("File.Write", true, RestrictedNetwork::None, false, false),
        (
            "Http.Connect",
            false,
            RestrictedNetwork::Relay,
            false,
            false,
        ),
        ("Http.Listen", false, RestrictedNetwork::AllIp, false, false),
        // 前に Http.Connect を確認し、今回 Http.Listen だけを使うときも、和は接続先を
        // 名指しで限らない（設計書 03-03「Confirmation in restricted mode」）。
        ("Http.Listen", false, RestrictedNetwork::AllIp, false, true),
        (
            "Http.Connect,Http.Listen",
            false,
            RestrictedNetwork::AllIp,
            false,
            false,
        ),
        ("Process.Run", false, RestrictedNetwork::None, true, false),
        ("Console.Write", true, RestrictedNetwork::Relay, true, false),
    ] {
        let declaration = if uses.is_empty() || uses == "file-level Log" {
            String::new()
        } else {
            format!(" uses {uses}")
        };
        let shared = if uses == "file-level Log" {
            "uses Log\n"
        } else {
            ""
        };
        fs::write(
            f.project.join("scope.bnt"),
            format!(
                "import Benitoite.Unofficial.IO.File\nimport Benitoite.Unofficial.Network.Http\nimport Benitoite.Unofficial.IO.Process\nimport Benitoite.Unofficial.IO.Console\n{shared}function main() -> Unit{declaration}\n return ()\nend function\n"
            ),
        )?;
        let key = ConfirmKey::Run {
            path: f.project.join("scope.bnt"),
            entry_form: benitoiteh::benitoite::report::EntryForm::SingleFile,
        };
        f.confirmed.clear();
        if uses == "Console.Write" {
            f.confirmed.insert(
                key.clone(),
                [Effect::FileWrite, Effect::HttpConnect, Effect::ProcessRun]
                    .into_iter()
                    .collect(),
            );
        }
        if previous_connect {
            f.confirmed
                .insert(key.clone(), [Effect::HttpConnect].into_iter().collect());
        }
        let output = f.call(json!({"path":"scope.bnt"}), false, "scope", &stop);
        let facts = &output.approval.as_ref().ok_or(format!("{output:?}"))?.facts;
        if uses.contains("Log") {
            assert_eq!(facts.effects, ["Log"]);
        }
        let restricted = facts.restricted.as_ref().ok_or("restricted facts")?;
        let mut writable = Vec::new();
        if write {
            writable.push(f.project.clone());
        }
        writable.push(f.session.temporary_dir().into());
        assert_eq!(restricted.writable, writable, "{uses}");
        assert_eq!(restricted.network, network, "{uses}");
        assert_eq!(restricted.process_run, programs, "{uses}");
        assert_eq!(
            restricted.http_connect,
            uses == "Console.Write" || uses.contains("Http.Connect") || previous_connect,
            "{uses}"
        );
        let mut expected_programs = vec![processor.clone()];
        if programs {
            expected_programs.push("/usr/bin/sort".into());
        }
        assert_eq!(restricted.programs, expected_programs, "{uses}");
        // 確認の記録で使う直列化でも実の範囲を失わない。
        let json = serde_json::to_value(facts)?;
        assert_eq!(
            json.get("restricted")
                .and_then(|value| value.get("network")),
            Some(&serde_json::to_value(network)?)
        );
        assert_eq!(
            serde_json::from_value::<approval::ApprovalFacts>(json)?,
            *facts
        );
        if uses.is_empty() {
            // 欄の追加より前の確認の記録も読める。
            let mut legacy = serde_json::to_value(facts)?;
            legacy
                .get_mut("restricted")
                .and_then(serde_json::Value::as_object_mut)
                .ok_or("restricted record")?
                .remove("process_run");
            let legacy: approval::ApprovalFacts = serde_json::from_value(legacy)?;
            assert!(!legacy.restricted.ok_or("legacy restricted")?.process_run);
        }
    }
    Ok(())
}

// 関門: die と runtime が診断に読めないと次の道具は実装できない。本物の行で確認する。
#[test]
fn real_die_and_runtime_reports_use_the_existing_diagnostic_contract() -> TestResult {
    let f = Fixture::new()?;
    for (name, source, kind, code) in [
        (
            "die",
            "import Benitoite.Unofficial.IO.Process\nfunction main() -> Unit uses Process.Exit\n bind value <- try Option.None or die(\"failure\")\nend function",
            "die",
            None,
        ),
        (
            "runtime",
            "import Benitoite.Unofficial.IO.Console\nfunction main() -> Unit uses Console.Write\n Console.write(\"${1 div 0}\")\nend function",
            "runtime",
            Some("R0101"),
        ),
    ] {
        let path = f.project.join(format!("{name}.bnt"));
        fs::write(&path, source)?;
        let out = std::process::Command::new(support::benitoite()?)
            .args([
                "run",
                "--diagnostics=json",
                "--allow-effects=Console.Write,Process.Exit",
            ])
            .arg(path)
            .output()?;
        assert_eq!(out.status.code(), Some(1));
        let parsed = diagnostics::parse(&out.stderr);
        assert!(
            parsed
                .diagnostics
                .iter()
                .any(|d| d.kind == kind && d.code.as_deref() == code),
            "{parsed:?}"
        );
    }
    Ok(())
}

// 関門: 報告の範囲と上限を事実へ写さないと、確認の画面に広がりを示せない。
#[test]
fn ranged_effects_and_limits_are_read_from_the_real_report() -> TestResult {
    use benitoiteh::benitoite::bounds::Scope;
    use benitoiteh::benitoite::limits::LimitKind;
    let mut f = Fixture::new()?;
    let stop = AtomicBool::new(false);
    fs::write(
        f.project.join("ranged.bnt"),
        "import Benitoite.Unofficial.IO.File\nfunction main() -> Unit uses File.Write[\"/data/**\"]\n ()\nend function\n",
    )?;
    let output = f.call(json!({"path":"ranged.bnt"}), false, "ranged", &stop);
    let facts = &output.approval.as_ref().ok_or(format!("{output:?}"))?.facts;
    assert_eq!(facts.effects, ["File.Write"]);
    assert!(facts.bounds.iter().any(|bound| {
        bound.name == Effect::FileWrite
            && bound.scope
                == Scope::PathTree {
                    path: "/data".into(),
                }
    }));
    let limits = facts.limits.first().ok_or("limits")?;
    assert_eq!(
        limits.field(LimitKind::WasmMemory).measure(),
        Some(64 * 1024 * 1024)
    );
    assert_eq!(
        limits.field(LimitKind::MaxCallStack).measure(),
        Some(1024 * 1024 * 1024)
    );
    // 確認の後に範囲を広げると、再検査で拒む（実行の文脈が無くても判定は先に返る）。
    f.confirm(&output)?;
    fs::write(
        f.project.join("ranged.bnt"),
        "import Benitoite.Unofficial.IO.File\nfunction main() -> Unit uses File.Write[\"/**\"]\n ()\nend function\n",
    )?;
    let changed = f.call(json!({"path":"ranged.bnt"}), true, "ranged-changed", &stop);
    assert!(
        changed.is_error && changed.text.starts_with("The script changed"),
        "{changed:?}"
    );
    // 記憶した同じ原子は覆う。範囲を戻せば実行の手前まで進む。
    fs::write(
        f.project.join("ranged.bnt"),
        "import Benitoite.Unofficial.IO.File\nfunction main() -> Unit uses File.Write[\"/data/**\"]\n ()\nend function\n",
    )?;
    let same = f.call(json!({"path":"ranged.bnt"}), true, "ranged-same", &stop);
    assert!(
        same.is_error
            && same
                .text
                .contains("script execution context is unavailable")
            && !same.text.starts_with("The script changed"),
        "{same:?}"
    );
    Ok(())
}

// 関門: ディレクトリの入口を単一ファイルと同じ確認として扱うと、package.bnt の設定と
// 依存を見ないまま実行を許す。入口の形ごとに確認の記憶と報告を分ける。
#[test]
fn directory_entries_use_projects_and_never_share_confirmation_with_files() -> TestResult {
    use benitoiteh::benitoite::report::EntryForm;
    let mut f = Fixture::new()?;
    let stop = AtomicBool::new(false);
    fs::create_dir_all(f.project.join("proj"))?;
    fs::write(f.project.join("proj/package.bnt"), "language \"0.0.15\"\n")?;
    fs::write(f.project.join("proj/main.bnt"), PURE)?;

    // 単一ファイルの入口は、隣の package.bnt も依存も読まない。
    let file = f.call(json!({"path":"proj/main.bnt"}), false, "file", &stop);
    let facts = &file.approval.as_ref().ok_or(format!("{file:?}"))?.facts;
    assert_eq!(facts.entry_form, EntryForm::SingleFile);
    assert_eq!(facts.targets, [f.project.join("proj/main.bnt")]);
    assert_eq!(facts.unread_imports, 0, "{facts:?}");
    assert!(
        facts
            .sources
            .iter()
            .all(|source| !source.display_path.ends_with("package.bnt")),
        "{facts:?}"
    );
    f.confirm(&file)?;

    // 同じ main.bnt でも、ディレクトリの入口は別の確認として package.bnt を読む。
    let directory = f.call(json!({"path":"proj"}), false, "directory", &stop);
    let facts = &directory
        .approval
        .as_ref()
        .ok_or(format!("{directory:?}"))?
        .facts;
    assert_eq!(facts.entry_form, EntryForm::Project);
    assert_eq!(facts.targets, [f.project.join("proj")]);
    assert!(
        facts
            .sources
            .iter()
            .any(|source| source.display_path.ends_with("package.bnt")),
        "{facts:?}"
    );
    assert_eq!(facts.unread_imports, 0, "{facts:?}");
    f.confirm(&directory)?;

    // 記録した形の中では、二度目以後の呼び出しを確認しない。形が違えば共有しない。
    assert!(
        f.call(json!({"path":"proj"}), false, "directory-again", &stop)
            .approval
            .is_none()
    );
    assert!(
        f.call(json!({"path":"proj/main.bnt"}), false, "file-again", &stop)
            .approval
            .is_none()
    );

    // プロジェクトの根そのものは `.` と表示する。
    fs::write(f.project.join("main.bnt"), PURE)?;
    let root = f.call(json!({"path":"."}), false, "root", &stop);
    let request = root.approval.as_ref().ok_or(format!("{root:?}"))?;
    assert_eq!(request.facts.entry_form, EntryForm::Project);
    assert_eq!(request.summary, "Run . with effects: none");

    // 設定のファイルは入口にできない。開いた後の実のパスの名前で断り、処理系を起動しない。
    fs::write(f.project.join("package.bnt"), "language \"0.0.15\"\n")?;
    std::os::unix::fs::symlink("package.bnt", f.project.join("settings.bnt"))?;
    for path in ["package.bnt", "settings.bnt"] {
        let out = f.call(json!({"path":path}), false, "package", &stop);
        assert!(
            out.is_error && out.approval.is_none() && out.processor_launches == 0,
            "{path}: {out:?}"
        );
        assert!(out.text.contains("package.bnt"), "{path}: {out:?}");
    }

    // main.bnt の無いディレクトリは、処理系の使い方の誤りを一回の起動で返す。
    fs::create_dir(f.project.join("empty"))?;
    let empty = f.call(json!({"path":"empty"}), false, "empty", &stop);
    assert!(
        empty.is_error && empty.approval.is_none() && empty.processor_launches == 1,
        "{empty:?}"
    );
    assert!(empty.text.contains("main.bnt"), "{empty:?}");
    Ok(())
}

// 関門: 同じ実のパスでも、入口の形がファイルからディレクトリに変わったら記憶で通さない。
#[test]
fn confirmation_is_not_shared_when_the_same_path_changes_entry_form() -> TestResult {
    use benitoiteh::benitoite::report::EntryForm;
    let mut f = Fixture::new()?;
    let stop = AtomicBool::new(false);
    let path = f.project.join("x.bnt");
    fs::write(&path, PURE)?;
    let file = f.call(json!({"path":"x.bnt"}), false, "file", &stop);
    assert_eq!(
        file.approval
            .as_ref()
            .ok_or(format!("{file:?}"))?
            .facts
            .entry_form,
        EntryForm::SingleFile
    );
    f.confirm(&file)?;
    // 同じ名前をディレクトリに置き換える。記憶の鍵はパスが同じでも形が違う。
    fs::rename(&path, f.root.join("x.bnt.saved"))?;
    fs::create_dir(&path)?;
    fs::write(path.join("main.bnt"), PURE)?;
    fs::write(path.join("package.bnt"), "language \"0.0.15\"\n")?;
    let directory = f.call(json!({"path":"x.bnt"}), false, "directory", &stop);
    let request = directory
        .approval
        .as_ref()
        .ok_or(format!("{directory:?}"))?;
    assert_eq!(request.facts.entry_form, EntryForm::Project);
    assert_eq!(request.facts.targets.len(), 1);
    assert_eq!(request.facts.targets.first(), Some(&path));
    f.confirm(&directory)?;
    // 逆の向きも、ディレクトリの記憶をファイルの入口に使わない。
    f.confirmed.clear();
    let again = f.call(json!({"path":"x.bnt"}), false, "directory-again", &stop);
    f.confirm(&again)?;
    fs::rename(&path, f.root.join("x.bnt.directory"))?;
    fs::write(&path, PURE)?;
    let file_again = f.call(json!({"path":"x.bnt"}), false, "file-again", &stop);
    let request = file_again
        .approval
        .as_ref()
        .ok_or(format!("{file_again:?}"))?;
    assert_eq!(request.facts.entry_form, EntryForm::SingleFile);
    assert_eq!(request.facts.targets, [path]);
    Ok(())
}

// 関門: 実行ごとのディレクトリを作れないときは、処理系を起動せずに道具の誤りにする。
#[test]
fn tmp_creation_failure_is_a_tool_error_without_launching_the_script() -> TestResult {
    if rustix::process::getuid().as_raw() == 0 {
        return Ok(());
    }
    let mut f = Fixture::new()?;
    f.sandbox()?;
    let stop = AtomicBool::new(false);
    fs::write(f.project.join("main.bnt"), PURE)?;
    let first = f.call(
        json!({"path":"main.bnt"}),
        false,
        "tmp-failure-inspect",
        &stop,
    );
    f.confirm(&first)?;
    let query = Arc::clone(f.context.check_query.as_ref().ok_or("query")?);
    let session = f.session.temporary_dir().to_owned();
    let restricted = session.clone();
    f.query(Arc::new(move |args, limits, cancelled| {
        let output = query(args, limits, cancelled)?;
        std::fs::set_permissions(&restricted, std::fs::Permissions::from_mode(0o500))
            .map_err(benitoiteh::benitoite::BenitoiteError::Io)?;
        Ok(output)
    }));
    let output = f.call(json!({"path":"main.bnt"}), true, "tmp-failure", &stop);
    std::fs::set_permissions(&session, std::fs::Permissions::from_mode(0o700))?;
    assert!(
        output.is_error
            && output.text.contains("per-run temporary directory")
            && output.processor_launches == 1,
        "{output:?}"
    );
    let run_directories: Vec<_> = fs::read_dir(&session)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("run-"))
        })
        .collect();
    assert!(run_directories.is_empty(), "{run_directories:?}");
    Ok(())
}

// 関門: 一回限りの許可は、確認した入口の形を持ち越し、形が変わったら実行しない。
#[test]
fn one_time_entry_form_is_checked_before_execution() -> TestResult {
    for (case, one_time) in [("once", 0u8), ("allow", 1u8)] {
        let mut f = Fixture::new()?;
        f.sandbox()?;
        let stop = AtomicBool::new(false);
        let path = f.project.join("x.bnt");
        fs::write(&path, PURE)?;
        let first = f.call(json!({"path":"x.bnt"}), false, case, &stop);
        let request = first.approval.as_ref().ok_or(format!("{first:?}"))?;
        let one_time = if one_time == 0 {
            ConfirmedEffects::from_facts(&request.facts)
        } else {
            ConfirmedEffects::facts_all_names(&request.facts)
        };
        fs::rename(&path, f.root.join("x.bnt.saved"))?;
        fs::create_dir(&path)?;
        fs::write(path.join("main.bnt"), PURE)?;
        fs::write(path.join("package.bnt"), "language \"0.0.15\"\n")?;
        let call = f.tools.validate("benitoite_run", json!({"path":"x.bnt"}))?;
        let output = f.tools.execute_validated(
            &f.context,
            &call,
            ApprovalStatus::Approved,
            Invocation {
                call_id: case,
                cancelled: &stop,
                confirmed_effects: &f.confirmed,
                call_approved_effects: Some(&one_time),
                session_domains: &BTreeSet::new(),
            },
        );
        assert!(
            output.is_error
                && output.text.contains("no longer the entry form")
                && !output
                    .text
                    .contains("The script changed after the effects were confirmed")
                && output.processor_launches == 1,
            "{case}: {output:?}"
        );
    }
    Ok(())
}

// 関門: 確認の後、実行の直前に入口の種類が変わったら、処理系を起動しない。
#[test]
fn changing_the_entry_kind_between_confirmation_and_execution_is_refused() -> TestResult {
    let mut f = Fixture::new()?;
    f.sandbox()?;
    let stop = AtomicBool::new(false);
    let path = f.project.join("x.bnt");
    fs::write(&path, PURE)?;
    let first = f.call(json!({"path":"x.bnt"}), false, "first", &stop);
    f.confirm(&first)?;
    let query = Arc::clone(f.context.check_query.as_ref().ok_or("query")?);
    let replaced = path.clone();
    let saved = f.root.join("x.bnt.saved");
    let calls = Arc::new(AtomicUsize::new(0));
    f.query(Arc::new(move |args, limits, cancelled| {
        let output = query(args, limits, cancelled)?;
        if calls.fetch_add(1, Ordering::AcqRel) == 0 {
            fs::rename(&replaced, &saved)?;
            fs::create_dir(&replaced)?;
            fs::write(replaced.join("main.bnt"), PURE)?;
            fs::write(replaced.join("package.bnt"), "language \"0.0.15\"\n")?;
        }
        Ok(output)
    }));
    let out = f.call(json!({"path":"x.bnt"}), true, "approved", &stop);
    assert!(
        out.is_error && out.text.contains("no longer the entry form"),
        "{out:?}"
    );
    Ok(())
}

// 関門: 根の外を指す `../` の依存を、ハーネスが読めるソースとして扱わない。
#[test]
fn directory_entries_count_dependencies_above_the_root_as_unread() -> TestResult {
    let mut f = Fixture::new()?;
    let stop = AtomicBool::new(false);
    fs::create_dir_all(f.project.join("dep"))?;
    fs::write(
        f.project.join("dep/package.bnt"),
        "language \"0.0.15\"\npackage Dep\n license \"MIT\"\nend package\n",
    )?;
    fs::create_dir_all(f.project.join("proj"))?;
    fs::write(
        f.project.join("proj/package.bnt"),
        "language \"0.0.15\"\ndependency Dep\n path \"../dep\"\nend dependency\n",
    )?;
    fs::write(f.project.join("proj/main.bnt"), PURE)?;
    let out = f.call(json!({"path":"proj"}), false, "dependency", &stop);
    let request = out.approval.as_ref().ok_or(format!("{out:?}"))?;
    assert_eq!(request.facts.unread_imports, 1, "{request:?}");
    assert!(
        request
            .facts
            .sources
            .iter()
            .any(|source| source.display_path.contains("/../")),
        "{request:?}"
    );
    // 読まないソースがある実行は、確認した後も毎回確認を求める。
    f.confirm(&out)?;
    let again = f.call(json!({"path":"proj"}), false, "dependency-again", &stop);
    assert!(
        again
            .approval
            .as_ref()
            .is_some_and(|request| request.facts.unread_imports > 0),
        "{again:?}"
    );
    Ok(())
}

// 関門: ディレクトリの入口の main.bnt が外へのリンクや除外に当たるときも、
// 読まないソースとして確認を求める。入口のディレクトリだけを調べて済ませない。
#[test]
fn directory_entries_count_unread_main_bnt_links_and_exclusions() -> TestResult {
    for case in ["link", "excluded"] {
        let mut f = Fixture::new()?;
        let stop = AtomicBool::new(false);
        fs::create_dir(f.project.join("proj"))?;
        match case {
            "link" => {
                let outside = f.root.join("outside.bnt");
                fs::write(&outside, PURE)?;
                std::os::unix::fs::symlink(&outside, f.project.join("proj/main.bnt"))?;
            }
            "excluded" => {
                fs::write(f.project.join("proj/main.bnt"), PURE)?;
                f.exclude(&["proj/main.bnt"])?;
            }
            other => return Err(format!("unknown case {other}").into()),
        }
        let out = f.call(json!({"path":"proj"}), false, case, &stop);
        let request = out
            .approval
            .as_ref()
            .ok_or_else(|| format!("{case}: {out:?}"))?;
        assert!(request.facts.unread_imports > 0, "{case}: {request:?}");
    }
    Ok(())
}

// 関門: ディレクトリの入口で package.bnt の上限と、main の範囲を確認の事実に残す。
#[test]
fn directory_entries_read_package_limits_and_main_bounds() -> TestResult {
    use benitoiteh::benitoite::bounds::Scope;
    use benitoiteh::benitoite::limits::LimitKind;
    let f = Fixture::new()?;
    let stop = AtomicBool::new(false);
    fs::create_dir(f.project.join("proj"))?;
    fs::write(
        f.project.join("proj/package.bnt"),
        "language \"0.0.15\"\nlimits\n  wasm-memory \"4GiB\"\nend limits\n",
    )?;
    fs::write(
        f.project.join("proj/main.bnt"),
        "import Benitoite.Unofficial.IO.File\nfunction main() -> Unit uses File.Write[\"/data/**\"]\n ()\nend function\n",
    )?;
    let out = f.call(json!({"path":"proj"}), false, "project", &stop);
    let facts = &out.approval.as_ref().ok_or(format!("{out:?}"))?.facts;
    assert!(facts.bounds.iter().any(|bound| {
        bound.name == Effect::FileWrite
            && bound.scope
                == Scope::PathTree {
                    path: "/data".into(),
                }
    }));
    let limits = facts.limits.first().ok_or("limits")?;
    assert_eq!(
        limits.field(LimitKind::WasmMemory).measure(),
        Some(4 * 1024 * 1024 * 1024)
    );
    assert!(matches!(
        limits.field(LimitKind::WasmMemory),
        benitoiteh::benitoite::limits::FieldLimit::Value { source, .. }
            if source == "entryPackage"
    ));
    Ok(())
}

// 関門: 未読の取り込み 1 件で確認した後、件数が変わらなければ、承認の要求と実行で
// 呼び出し ID が違っても実行の手前まで進む。確認の単位（対象と入口の形）で印を引く。
#[test]
fn approved_run_with_unread_one_runs_when_the_count_is_unchanged() -> TestResult {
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
    f.exclude(&["Secrets/**"])?;
    let stop = AtomicBool::new(false);
    let first = f.call(json!({"path":"main.bnt"}), false, "ask", &stop);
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
    let out = f.call(json!({"path":"main.bnt"}), true, "approved", &stop);
    assert!(
        out.text.contains("execution context is unavailable")
            && !out.text.contains("changed after the approval"),
        "{out:?}"
    );
    Ok(())
}
