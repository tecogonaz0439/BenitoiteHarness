//! テストの対象を検査し、確認した集合の権限で実行する（設計書 01-03、03-03、04-01）。

use super::{
    ApprovalRequest, ApprovalStatus, ConfirmKey, Invocation, ToolContext, ToolError, ToolOutput,
    benitoite_process::{
        Stderr, append, create_run_directory_if_accepted, finish, prepare, render,
        skipped_base_line, skipped_bases, test_arguments, test_check_arguments,
    },
    process_output::Output,
    text,
};
use crate::approval::{self, ApprovalFacts, ApprovalKind};
use crate::benitoite::{
    self, BenitoiteError, Effect, QueryLimits, StderrLimit, effects,
    report::{self, InspectionReport, ReportError, ReportKind},
    test_results::Results,
};
use crate::sandbox::run::{self, Leftovers, RunEnd, RunLimits, StopSignal};
use serde_json::Value;
use std::collections::BTreeSet;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

fn failure(error: &dyn std::fmt::Display) -> ToolError {
    ToolError::InvalidArguments(text::test_failure(error))
}

pub(super) fn execute(
    context: &ToolContext,
    arguments: &Value,
    approval: ApprovalStatus,
    invocation: Invocation<'_>,
) -> Result<ToolOutput, ToolError> {
    let values = arguments
        .get("paths")
        .and_then(Value::as_array)
        .ok_or_else(|| ToolError::InvalidArguments(text::TEST_PATHS_EMPTY.into()))?;
    if values.is_empty() {
        return Err(ToolError::InvalidArguments(text::TEST_PATHS_EMPTY.into()));
    }
    if values.len() > 100 {
        return Err(ToolError::InvalidArguments(text::TEST_PATHS_LIMIT.into()));
    }
    let mut targets = Vec::new();
    let mut seen = BTreeSet::new();
    let mut supplied = Vec::new();
    for value in values {
        let value = value
            .as_str()
            .ok_or_else(|| ToolError::InvalidArguments(text::TEST_PATH.into()))?;
        supplied.push(value);
        let path = Path::new(value);
        let directory = std::fs::metadata(context.requested_path(path)).is_ok_and(|m| m.is_dir());
        let real = if directory {
            context.search_path(path)?.real_path
        } else {
            context.open_file(path, false)?.real_path
        };
        if real.to_str().is_none() || (!directory && real.extension().is_none_or(|s| s != "bnt")) {
            return Err(ToolError::InvalidArguments(text::TEST_PATH.into()));
        }
        if seen.insert(real.clone()) {
            targets.push(real);
        }
    }
    let path = supplied.join(", ");
    let Some(query) = &context.check_query else {
        return Ok(ToolOutput::error(benitoite::text::inspection_failure(
            &path,
            text::SKILL_UNAVAILABLE,
        )));
    };
    let query_args = test_check_arguments(&targets);
    let report = match query(
        &query_args,
        QueryLimits {
            timeout: Duration::from_secs(30),
            stderr: StderrLimit::KeepFirst(64 * 1024),
            ..QueryLimits::default()
        },
        invocation.cancelled,
    ) {
        Ok(output) => report::parse(&output.stdout, Some(0), ReportKind::Test),
        Err(BenitoiteError::Exit { code, stdout, .. }) => {
            report::parse(&stdout, code, ReportKind::Test)
        }
        Err(error) => {
            let message = if matches!(error, BenitoiteError::OutputLimit) {
                error.to_string()
            } else {
                benitoite::text::inspection_failure(&path, &benitoite::skill::report_reason(&error))
            };
            return Ok(ToolOutput {
                processor_launches: 1,
                ..ToolOutput::error(message)
            });
        }
    };
    let report = match report {
        Ok(report) => report,
        Err(error) => {
            let message = match error {
                ReportError::Check(diagnostics) => {
                    render(diagnostics, context, invocation.cancelled)
                }
                ReportError::Invalid(reason) => benitoite::text::inspection_failure(&path, &reason),
            };
            return Ok(ToolOutput {
                processor_launches: 1,
                ..ToolOutput::error(message)
            });
        }
    };
    let confirmation: BTreeSet<_> = report
        .effects
        .iter()
        .copied()
        .filter(|e| *e != Effect::AssertCheck)
        .collect();
    let write_agents = super::benitoite_process::write_agents(arguments);
    if write_agents && !confirmation.contains(&Effect::FileWrite) {
        return Ok(ToolOutput {
            processor_launches: 1,
            ..ToolOutput::error(text::WRITE_AGENTS_WITHOUT_FILE_WRITE)
        });
    }
    let mut facts = ApprovalFacts {
        agents_write: write_agents,
        targets: targets.clone(),
        effects: effects::names(&confirmation, false),
        shell_reference: report.shell_reference && report.effects.contains(&Effect::ProcessRun),
        sources: report.sources.clone(),
        unread_imports: benitoite::diagnostics::unread_imports(
            &report.sources,
            context,
            invocation.cancelled,
        ),
        ..ApprovalFacts::default()
    };
    let key = ConfirmKey::from_facts(ApprovalKind::TestEffects, &facts).ok_or(ToolError::State)?;
    let previous = invocation.confirmed_effects.get(&key);
    facts.restricted = super::benitoite_process::restricted_facts(context, &confirmation, previous);
    // 尋ねられない経路では、承認の件数と比べる前に、未読が 1 件以上なら断る
    // （設計書 03-03「Non-interactive handling」）。
    if facts.unread_imports > 0 && approval == ApprovalStatus::Approved && context.noninteractive {
        return Ok(ToolOutput {
            processor_launches: 1,
            ..ToolOutput::error(approval::unread_imports_denied(
                &facts,
                context.project.real_path(),
            ))
        });
    }
    let (bounds, bounds_covered) =
        approval::bound_facts(&report, &confirmation, previous, &BTreeSet::new());
    let (limits, limits_grew) = approval::limit_facts(&report.limits, previous);
    facts.bounds = bounds;
    facts.limits = limits;
    let current_atoms: Vec<_> = facts.bounds.iter().map(|bound| bound.atom()).collect();
    let session_confirmed = previous.is_some() && bounds_covered && !limits_grew;
    // ACP の allow_once ではセッションの confirmed_effects を広げず、この呼び出し限りの
    // 承認済み集合に収まるかを再検査で照合する（設計書 03-03「Confirmation in restricted mode」、05-03）。
    let call_confirmed = approval == ApprovalStatus::Approved
        && invocation.call_approved_effects.is_some_and(|effects| {
            effects.covers_all(&current_atoms)
                && !approval::limit_facts(&report.limits, Some(effects)).1
        });
    if !(session_confirmed || call_confirmed)
        || ((facts.unread_imports > 0 || write_agents) && approval == ApprovalStatus::Unapproved)
    {
        if approval == ApprovalStatus::Approved {
            let message = if report.limits.has_unknown() {
                benitoite::text::LIMITS_UNREADABLE
            } else {
                benitoite::text::EFFECTS_CHANGED
            };
            return Ok(ToolOutput {
                processor_launches: 1,
                ..ToolOutput::error(message)
            });
        }
        if let Some(previous) = previous {
            let names = previous.names();
            facts.added_effects =
                effects::names(&confirmation.difference(&names).copied().collect(), false);
        }
        // 確認の画面に示す件数を、この呼び出しの印として残す。対話の承認は、答えを
        // 受け取った後に同じ件数を印に残し直す（設計書 03-03「Confirmation in restricted mode」）。
        context.mark_approved_unread(&key, facts.unread_imports)?;
        let summary = approval::test_effects_summary(&facts, context.project.real_path());
        let mut output = ToolOutput::needs_approval(ApprovalRequest {
            kind: ApprovalKind::TestEffects,
            facts,
            summary,
            justification: None,
        });
        output.processor_launches = 1;
        return Ok(output);
    }
    // エフェクトの範囲と上限が広がった・上がった判定を先に行い、それが通った後に
    // 承認したときの未読の件数を照らす（設計書 03-03「Confirmation in restricted mode」）。
    if approval == ApprovalStatus::Approved
        && context.approved_unread_changed(&key, facts.unread_imports)?
    {
        let message = if context.noninteractive {
            approval::unread_imports_denied(&facts, context.project.real_path())
        } else {
            benitoite::text::UNREAD_IMPORTS_CHANGED.to_owned()
        };
        return Ok(ToolOutput {
            processor_launches: 1,
            ..ToolOutput::error(message)
        });
    }
    let limits_line = crate::benitoite::limits::tool_result_line(&report.limits, &targets, true);
    // 利用者が確認した範囲のうち、全対象でない原子が覆う今回の原子だけを、中継の名指しとして渡す
    // （設計書 03-02「Network relay」）。
    let named =
        super::benitoite_run::named_endpoints(&report, previous, invocation.call_approved_effects);
    // 表示のパスは信頼しない文字列なので、確認の事実に入れる前に制御文字を見せる形にする
    // （設計書 03-03「Network confirmation」）。
    let command_path = crate::ui::terminal_text(&path, false);
    let result = execute_report(
        context,
        &targets,
        report,
        &invocation,
        write_agents,
        format!("benitoite_test {command_path}"),
        named,
    );
    // 失敗した起動も問い合わせの一回は数える。起動に到達した分は実行側で加算する。
    Ok(match result {
        Ok(mut output) => {
            if let Some(line) = &limits_line {
                append(&mut output.text, line);
            }
            output.processor_launches = output.processor_launches.saturating_add(1);
            output
        }
        Err(error) => {
            let mut output = ToolOutput {
                processor_launches: 1,
                ..ToolOutput::error(error.to_string())
            };
            if let Some(line) = &limits_line {
                append(&mut output.text, line);
            }
            output
        }
    })
}

fn execute_report(
    context: &ToolContext,
    targets: &[PathBuf],
    report: InspectionReport,
    invocation: &Invocation<'_>,
    write_agents: bool,
    command_text: String,
    named: Vec<crate::benitoite::bounds::Scope>,
) -> Result<ToolOutput, ToolError> {
    let (Some(run), Some(session)) = (&context.run, &context.session) else {
        return Err(ToolError::InvalidArguments(text::TEST_CONTEXT.into()));
    };
    // 実行ごとの一時ディレクトリは、実行の直前にセッションの一時ディレクトリの下に作る。
    // 検査の問い合わせには作らない（設計書 04-01「Starting the language implementation」、01-05）。
    let temporary = create_run_directory_if_accepted(&context.temporary)?;
    let tmp_path = temporary.as_ref().map_or_else(
        || context.temporary.real_path(),
        |directory| directory.real_path(),
    );
    let skipped = skipped_bases(&run.locations.project, tmp_path);
    let skipped_line = skipped_base_line(&skipped);
    let (command, relay) = prepare(
        run,
        &report.effects,
        command_text,
        |url| {
            test_arguments(
                &report.effects,
                url,
                targets,
                &run.locations.project,
                tmp_path,
            )
            .0
        },
        super::benitoite_process::RunSettings {
            named,
            piped: false,
            automatic: false,
            write_agents,
        },
    )
    .map_err(|e| failure(&e))?;
    let stdout = Arc::new(Mutex::new(Results::new(Output::new(
        session
            .spill_writer(&format!("{}-stdout", invocation.call_id))
            .map_err(|e| failure(&e))?,
        25 * 1024,
        1000,
    ))));
    let stderr = Arc::new(Mutex::new(Stderr::new(
        Output::new(
            session
                .spill_writer(&format!("{}-stderr", invocation.call_id))
                .map_err(|e| failure(&e))?,
            25 * 1024,
            1000,
        ),
        targets.to_vec(),
    )));
    context.checkpoint_before(
        crate::rewind::CheckpointReason::BenitoiteTest,
        None,
        invocation,
    )?;
    let outcome = run::run(
        command,
        Vec::new(),
        Arc::clone(&stdout),
        Arc::clone(&stderr),
        RunLimits {
            timeout: run.test_timeout,
            stop_signal: StopSignal::Interrupt,
            ..RunLimits::default()
        },
        invocation.cancelled,
    );
    // 出力の後始末の失敗で、起動の集計や残存プロセスでの停止を取り消さない。
    // （設計書 03-02「Child process cleanup」、07-02「Metrics」）。
    let possibly_remaining = outcome
        .as_ref()
        .is_ok_and(|outcome| outcome.leftovers == Leftovers::PossiblyRemaining);
    let result: Result<ToolOutput, ToolError> = (|| {
        let mut stdout = stdout.lock().unwrap_or_else(PoisonError::into_inner);
        let mut stderr = stderr.lock().unwrap_or_else(PoisonError::into_inner);
        stdout.end_line()?;
        stdout.closed = true;
        stderr.end_line()?;
        stderr.closed = true;
        let (stdout_text, spill) = finish(&mut stdout.other, session)?;
        let (stderr_text, stderr_spill) = finish(&mut stderr.other, session)?;
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(error) => {
                return Ok(ToolOutput {
                    processor_launches: 1,
                    spill,
                    stderr_spill,
                    ..ToolOutput::error(text::test_failure(&error))
                });
            }
        };
        let code = outcome
            .status
            .code()
            .unwrap_or_else(|| 128_i32.saturating_add(outcome.status.signal().unwrap_or(0)));
        let changed = code == 2 && stderr.effects_changed;
        let mut body = stdout.render(context, invocation.cancelled);
        let mut other = String::new();
        if !stdout_text.is_empty() {
            append(&mut other, text::RUN_STDOUT);
            append(&mut other, &stdout_text);
        }
        if !stderr_text.is_empty() {
            append(&mut other, text::RUN_STDERR);
            append(&mut other, &stderr_text);
        }
        append(
            &mut other,
            &render(
                std::mem::take(&mut stderr.diagnostics),
                context,
                invocation.cancelled,
            ),
        );
        if stderr.omitted > 0 {
            append(
                &mut other,
                &text::run_diagnostics_omitted(stderr.omitted, stderr.omitted_error),
            );
        }
        let budget = super::truncate::MAX_OUTPUT_BYTES
            .saturating_sub(body.len())
            .saturating_sub(2048);
        let other = super::truncate::truncate(
            &other,
            super::truncate::Side::Head,
            usize::MAX,
            budget,
            text::TEST_RESULT_TRUNCATED,
        )
        .text;
        append(&mut body, &other);
        if changed {
            append(&mut body, benitoite::text::EFFECTS_CHANGED);
        }
        let (summary, passed) = stdout.summary(code, outcome.end == RunEnd::Exited);
        append(&mut body, &summary);
        append(&mut body, &text::bash_exit(code));
        match outcome.end {
            RunEnd::TimedOut => {
                append(&mut body, &text::test_timed_out(run.test_timeout.as_secs()))
            }
            RunEnd::Cancelled => append(&mut body, text::TEST_CANCELLED),
            RunEnd::Exited => {}
        }
        let stop_run = if outcome.leftovers == Leftovers::PossiblyRemaining {
            append(&mut body, text::TEST_LEFTOVERS);
            Some(crate::agent::text::LEFTOVER_PROCESSES.into())
        } else {
            None
        };
        Ok(ToolOutput {
            screen: Some(text::screen_exit(code)),
            is_error: !passed || stop_run.is_some(),
            spill,
            stderr_spill,
            stop_run,
            processor_launches: 1,
            ..ToolOutput::success(body)
        })
    })();
    let mut output = result.unwrap_or_else(|error| {
        let mut output = ToolOutput {
            processor_launches: 1,
            ..ToolOutput::error(error.to_string())
        };
        if possibly_remaining {
            append(&mut output.text, text::TEST_LEFTOVERS);
            output.stop_run = Some(crate::agent::text::LEFTOVER_PROCESSES.into());
        }
        output
    });
    // 中継が断った宛先と理由を、推定でなく事実として返す（設計書 03-02「Network relay」）。
    // 基点を渡さなかった行と Limits の行より前に置く。
    if let Some(relay) = &relay {
        for denial in relay.run.denials() {
            append(&mut output.text, &denial);
        }
    }
    if let Some(line) = &skipped_line {
        append(&mut output.text, line);
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    //! 非対話で承認済みのときの無条件の断りを、道具の層で確かめる
    //! （設計書 03-03「Non-interactive handling」）。

    use super::*;
    use crate::config::{Mode, ReadConfig, paths::DataPaths};
    use crate::safe_fs::ScopeRoot;
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::time::SystemTime;

    fn context(root: &Path, spill: &Path) -> Result<ToolContext, Box<dyn std::error::Error>> {
        let project = root.join("project");
        let temporary = root.join("temporary");
        std::fs::create_dir_all(&project)?;
        std::fs::create_dir_all(&temporary)?;
        std::fs::write(
            project.join("main.bnt"),
            "function main() -> Unit\n return ()\nend function\n",
        )?;
        for name in ["home", "config", "state", "tmp"] {
            std::fs::create_dir_all(root.join(name))?;
        }
        let paths = DataPaths::from_values(
            Some(&root.join("home")),
            Some(&root.join("config")),
            Some(&root.join("state")),
            Some(&root.join("tmp")),
        )?;
        let exclude = crate::tools::exclude::ExcludeRules::new(
            &project,
            &paths,
            spill,
            &ReadConfig::default(),
            &ReadConfig::default(),
        )?;
        let report = serde_json::json!({
            "kind": "testCheckReport",
            "schemaVersion": 1,
            "status": "ok",
            "complete": true,
            "executed": false,
            "aggregateEffects": {"basis": "declaredUpperBound", "expanded": []},
            "targets": [],
            "sources": [{
                "kind": "user",
                "displayPath": "main.bnt",
                "contentHash": {"algorithm": "sha256", "value": "0".repeat(64)}
            }]
        })
        .to_string()
        .into_bytes();
        let query: Arc<crate::benitoite::CheckQuery> = Arc::new(
            move |_args: &[std::ffi::OsString],
                  _limits: crate::benitoite::QueryLimits,
                  _cancelled: &AtomicBool| {
                Ok(crate::benitoite::QueryOutput {
                    stdout: report.clone(),
                    stderr: Vec::new(),
                })
            },
        );
        Ok(ToolContext::new(
            Mode::Restricted,
            ScopeRoot::open(&project)?,
            ScopeRoot::open(&temporary)?,
            ScopeRoot::open(spill)?,
            exclude,
        )
        .with_check_query(query))
    }

    // 関門: 非対話で Approved のとき、未読が 1 件以上なら、エフェクトの判定より先に
    // unread_imports_denied で断る（gamou の道具の層の守り）。
    #[test]
    fn noninteractive_approved_with_unread_is_denied_before_the_effect_check()
    -> Result<(), Box<dyn std::error::Error>> {
        let id = crate::session::SessionId::generate(SystemTime::now())?;
        let root = std::env::temp_dir().join(format!("bh-test-unread-{id}"));
        std::fs::create_dir(&root)?;
        let spill = root.join("spill");
        std::fs::create_dir(&spill)?;
        let mut context = context(&root, &spill)?;
        context.noninteractive = true;
        let stop = AtomicBool::new(false);
        let confirmed = BTreeMap::new();
        let domains = BTreeSet::new();
        let out = execute(
            &context,
            &serde_json::json!({"paths": ["main.bnt"]}),
            ApprovalStatus::Approved,
            Invocation {
                call_id: "test",
                cancelled: &stop,
                confirmed_effects: &confirmed,
                call_approved_effects: None,
                session_domains: &domains,
            },
        )?;
        assert!(
            out.is_error
                && out.text
                    == "main.bnt import files that benitoiteh does not read; run them interactively to confirm.",
            "{out:?}"
        );
        std::fs::remove_dir_all(&root)?;
        Ok(())
    }
}
