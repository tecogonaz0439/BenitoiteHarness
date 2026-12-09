//! 報告と確認を経て、同じ集合の権限だけで実行する（設計書 01-03、03-02、03-03、04-01）。

use super::{
    ApprovalRequest, ApprovalStatus, ConfirmKey, Invocation, ToolContext, ToolError, ToolOutput,
    benitoite_process::{ScriptRun, append, check_arguments, execute_report, render},
    read::string,
    text,
};
use crate::approval::{self, ApprovalFacts, ApprovalKind};
use crate::benitoite::{
    self, BenitoiteError, Effect, QueryLimits, StderrLimit, effects,
    report::{self, EntryForm, ReportError, ReportKind},
};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

pub(super) fn execute(
    context: &ToolContext,
    arguments: &Value,
    approval: ApprovalStatus,
    invocation: Invocation<'_>,
) -> Result<ToolOutput, ToolError> {
    let path = string(arguments, "path")?;
    let timeout = match arguments.get("timeout") {
        None => 120,
        Some(value) => value
            .as_u64()
            .filter(|n| (1..=600).contains(n))
            .ok_or_else(|| ToolError::InvalidArguments(text::BASH_TIMEOUT.into()))?,
    };
    let requested = Path::new(path);
    // test と同じ判定で入口を解く。ディレクトリはプロジェクトの入口であり、
    // main.bnt と package.bnt を処理系に読ませる（設計書 04-01「Starting the language implementation」）。
    let requested_directory =
        std::fs::metadata(context.requested_path(requested)).is_ok_and(|m| m.is_dir());
    let real_path = if requested_directory {
        context.search_path(requested)?.real_path
    } else {
        context.open_file(requested, false)?.real_path
    };
    // 入口の形は、リンクを解いた後の実のパスの種類で決める。要求したパスの種類を
    // そのまま使うと、解決の間に差し替えられたときに形を取り違える。
    let entry_form = entry_form_of(&real_path)?;
    if real_path.to_str().is_none() {
        return Err(ToolError::InvalidArguments(text::RUN_PATH.into()));
    }
    if entry_form == EntryForm::SingleFile {
        // 設定のファイルは入口にできない。開いた後の実のパスの名前で判定し、
        // リンクの名前で逃れさせない（設計書 04-01「Starting the language implementation」）。
        if real_path
            .file_name()
            .is_some_and(|name| name == "package.bnt")
        {
            return Err(ToolError::InvalidArguments(text::RUN_PACKAGE.into()));
        }
        if real_path.extension().is_none_or(|ext| ext != "bnt") {
            return Err(ToolError::InvalidArguments(text::RUN_PATH.into()));
        }
    }
    execute_script(
        context,
        arguments,
        ScriptPath {
            real: &real_path,
            display: path,
            entry_form,
        },
        approval,
        invocation,
        timeout,
        false,
    )
}

fn entry_form_of(path: &Path) -> Result<EntryForm, ToolError> {
    let metadata =
        std::fs::metadata(path).map_err(|_| ToolError::InvalidArguments(text::RUN_PATH.into()))?;
    if metadata.is_dir() {
        Ok(EntryForm::Project)
    } else if metadata.is_file() {
        Ok(EntryForm::SingleFile)
    } else {
        Err(ToolError::InvalidArguments(text::RUN_PATH.into()))
    }
}

pub(super) struct ScriptPath<'a> {
    pub(super) real: &'a Path,
    pub(super) display: &'a str,
    pub(super) entry_form: EntryForm,
}

// 一時スクリプトも同じ報告の検証と再検査を使い、初回の自動実行だけを分ける。
// （設計書 03-03「Scratch scripts」）。
pub(super) fn execute_script(
    context: &ToolContext,
    arguments: &Value,
    source: ScriptPath<'_>,
    approval: ApprovalStatus,
    invocation: Invocation<'_>,
    timeout: u64,
    scratch: bool,
) -> Result<ToolOutput, ToolError> {
    let real_path = source.real;
    let path = source.display;
    let Some(query) = &context.check_query else {
        return Ok(ToolOutput::error(benitoite::text::inspection_failure(
            path,
            text::SKILL_UNAVAILABLE,
        )));
    };
    let report = match query(
        &check_arguments(real_path),
        QueryLimits {
            timeout: Duration::from_secs(30),
            stderr: StderrLimit::KeepFirst(64 * 1024),
            ..QueryLimits::default()
        },
        invocation.cancelled,
    ) {
        Ok(output) => report::parse_with_entry_form(
            &output.stdout,
            Some(0),
            ReportKind::Run,
            source.entry_form,
        ),
        Err(BenitoiteError::Exit { code, stdout, .. }) => {
            report::parse_with_entry_form(&stdout, code, ReportKind::Run, source.entry_form)
        }
        Err(error) => {
            let message = if matches!(error, BenitoiteError::OutputLimit) {
                error.to_string()
            } else {
                benitoite::text::inspection_failure(path, &benitoite::skill::report_reason(&error))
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
                ReportError::Invalid(reason) => benitoite::text::inspection_failure(path, &reason),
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
    // .agents に書くには File.Write が要る。書く一回ごとに、前の確認によらず確かめる
    // （設計書 03-03「Writes to .agents」）。
    let write_agents = super::benitoite_process::write_agents(arguments);
    if write_agents && !confirmation.contains(&Effect::FileWrite) {
        return Ok(ToolOutput {
            processor_launches: 1,
            ..ToolOutput::error(text::WRITE_AGENTS_WITHOUT_FILE_WRITE)
        });
    }
    let mut facts = ApprovalFacts {
        agents_write: write_agents,
        targets: vec![real_path.to_owned()],
        entry_form: source.entry_form,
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
    let key = ConfirmKey::from_facts(ApprovalKind::Effects, &facts).ok_or(ToolError::State)?;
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
    // 一時スクリプトの確認なしの経路も、上限が不明な報告と、既定と違う上限の報告では使わない。
    // v0.0.15 の単一ファイルの入口では既定の値だけだが、規則として揃える（設計書 03-03）。
    let limits_need_confirmation = report.limits.has_unknown() || report.limits.has_non_default();
    let automatic = scratch
        && !write_agents
        && !limits_need_confirmation
        && approval == ApprovalStatus::Unapproved
        && facts.unread_imports == 0
        && confirmation.is_subset(
            &context
                .run
                .as_ref()
                .map(|run| run.scratch_auto_effects.clone())
                .unwrap_or_else(|| effects::scratch_auto_effects(&[])),
        );
    let retry_automatic = if scratch && approval == ApprovalStatus::Approved {
        context.take_scratch_automatic(invocation.call_id)?
    } else {
        BTreeSet::new()
    };
    let (bounds, bounds_covered) =
        approval::bound_facts(&report, &confirmation, previous, &retry_automatic);
    let (limits, limits_grew) = approval::limit_facts(&report.limits, previous);
    facts.bounds = bounds;
    facts.limits = limits;
    let current_atoms: Vec<_> = facts.bounds.iter().map(|bound| bound.atom()).collect();
    let session_confirmed = previous.is_some() && bounds_covered && !limits_grew;
    // ACP の allow_once ではセッションの confirmed_effects を広げず、この呼び出し限りの
    // 承認済み集合に収まるかを再検査で照合する（設計書 03-03「Confirmation in restricted mode」、05-03）。
    let call_confirmed = approval == ApprovalStatus::Approved
        && invocation.call_approved_effects.is_some_and(|effects| {
            // 一回限りの集合は、承認した事実の入口の形を持つ。今の入口の形と違えば、
            // 確認した形で実行しない（設計書 03-03「Confirmation in restricted mode」）。
            effects.entry_form == Some(source.entry_form)
                && effects.covers_all(&current_atoms)
                && !approval::limit_facts(&report.limits, Some(effects)).1
        });
    let confirmed = session_confirmed || call_confirmed;
    // 利用者が確認した範囲のうち、全対象でない原子が覆う今回の原子だけを、中継の名指しとして渡す。
    // 非対話の `--allow` と、記憶の全対象の原子だけが覆う場合は名指しにしない
    // （設計書 03-02「Network relay」）。
    let named = named_endpoints(&report, previous, invocation.call_approved_effects);
    // 確認した入口の形と、今の入口の形が違うときは、エフェクトの増加ではなく
    // 入口の形が変わったことを返す。一回限りの集合の形と、同じパスのもう一方の
    // 形の記憶のどちらでも見分ける（設計書 04-01「Starting the language implementation」）。
    // 再検査の問い合わせの間に入口そのものが入れ替わったときも、記録の鍵ではなく
    // 今の実のパスの種類で見分ける（設計書 04-01「Inspection report」）。
    let current_entry_form_changed =
        entry_form_of(real_path).is_ok_and(|form| form != source.entry_form);
    let entry_form_changed = current_entry_form_changed
        || invocation
            .call_approved_effects
            .is_some_and(|effects| {
                effects
                    .entry_form
                    .is_some_and(|form| form != source.entry_form)
            })
        || facts.targets.first().is_some_and(|path| {
            invocation.confirmed_effects.keys().any(|key| {
                matches!(key, ConfirmKey::Run { path: known, entry_form } if known == path && *entry_form != source.entry_form)
            })
        });
    let needs_confirmation = if scratch && approval == ApprovalStatus::Unapproved {
        !automatic
    } else {
        !confirmed
            || ((facts.unread_imports > 0 || write_agents)
                && approval == ApprovalStatus::Unapproved)
    };
    if approval == ApprovalStatus::Approved && !confirmed && entry_form_changed {
        return Ok(ToolOutput {
            processor_launches: 1,
            ..ToolOutput::error(text::RUN_ENTRY_FORM.to_owned())
        });
    }
    if needs_confirmation {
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
        if let Some(previous) = previous.filter(|_| !scratch) {
            let names = previous.names();
            facts.added_effects =
                effects::names(&confirmation.difference(&names).copied().collect(), false);
        }
        // 確認の画面に示す件数を、この呼び出しの印として残す。対話の承認は、答えを
        // 受け取った後に同じ件数を印に残し直す（設計書 03-03「Confirmation in restricted mode」）。
        context.mark_approved_unread(&key, facts.unread_imports)?;
        let summary = approval::effects_summary(&facts, context.project.real_path());
        let mut output = ToolOutput::needs_approval(ApprovalRequest {
            kind: ApprovalKind::Effects,
            facts,
            summary,
            justification: None,
        });
        output.processor_launches = 1;
        return Ok(output);
    }
    let limits_line = benitoite::limits::tool_result_line(&report.limits, &facts.targets, false);
    // 表示のパスは信頼しない文字列なので、確認の事実に入れる前に制御文字を見せる形にする
    // （設計書 03-03「Network confirmation」）。
    let command_path = crate::ui::terminal_text(path, false);
    let result = execute_report(
        context,
        arguments,
        real_path,
        report,
        ScriptRun {
            timeout,
            reason: if scratch {
                crate::rewind::CheckpointReason::BenitoiteScratch
            } else {
                crate::rewind::CheckpointReason::BenitoiteRun
            },
            // File.Read を自動の範囲だけで許した非対話の呼び直しも、読み取りを限る。
            // 対話で利用者が確認した範囲とは分ける（設計書 03-03「Non-interactive handling」）。
            automatic: automatic || retry_automatic.contains(&Effect::FileRead),
            write_agents,
            approved: approval == ApprovalStatus::Approved,
            key: key.clone(),
            entry_form: source.entry_form,
            // 実行の途中の確認には、処理系の実際の引数（合言葉を含む）を見せず、道具と
            // スクリプトだけを示す（設計書 03-03「Network confirmation」）。
            command: if scratch {
                format!("benitoite_scratch {command_path}")
            } else {
                format!("benitoite_run {command_path}")
            },
            named,
        },
        &invocation,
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

/// この実行の中継に渡す、利用者が確認した名指しの原子（設計書 03-02「Network relay」）。
///
/// 報告の `Http.Connect` の原子のうち、全対象でなく、記憶か一回限りの集合の、全対象でない
/// 原子に覆われるものだけを返す。非対話の `--allow` は全対象の原子しか作らないので、
/// ここから名指しは生まれない。
pub(super) fn named_endpoints(
    report: &crate::benitoite::report::InspectionReport,
    confirmed: Option<&crate::approval::ConfirmedEffects>,
    call: Option<&crate::approval::ConfirmedEffects>,
) -> Vec<crate::benitoite::bounds::Scope> {
    let Some(atoms) = report.bounds.get(&Effect::HttpConnect) else {
        return Vec::new();
    };
    let covering: Vec<&crate::benitoite::bounds::Scope> = confirmed
        .into_iter()
        .flat_map(|effects| effects.bounds.iter())
        .chain(call.into_iter().flat_map(|effects| effects.bounds.iter()))
        .filter(|bound| {
            bound.name == Effect::HttpConnect
                && !matches!(bound.scope, crate::benitoite::bounds::Scope::All)
        })
        .map(|bound| &bound.scope)
        .collect();
    atoms
        .iter()
        .filter(|atom| {
            !matches!(atom, crate::benitoite::bounds::Scope::All)
                && covering.iter().any(|named| named.covers(atom))
        })
        .cloned()
        .collect()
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
            "kind": "checkReport",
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

    // 関門: 名指しの原子は、報告の Http.Connect の原子のうち、全対象でなく、記憶か一回限りの
    // 集合の全対象でない原子に覆われるものだけにする。`--allow` の全対象の記憶と、
    // 記憶の全対象の原子だけでは名指しを作らない（設計書 03-02「Network relay」）。
    #[test]
    fn named_endpoints_require_a_confirmed_non_all_connect_range()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::approval::{ApprovalFacts, ConfirmedEffects};
        use crate::benitoite::{
            Effect,
            bounds::{BoundFact, EffectBound, HostNameKind, Ports, Scope, name_host},
        };

        let endpoint = |host: &str, port: u16| -> Result<Scope, Box<dyn std::error::Error>> {
            Ok(Scope::Endpoint {
                host: name_host(HostNameKind::Exact, host).ok_or("name")?,
                ports: Ports {
                    minimum: port,
                    maximum: port,
                },
            })
        };
        let atom = |scope| EffectBound {
            name: Effect::HttpConnect,
            scope,
        };
        let report = |scope| crate::benitoite::report::InspectionReport {
            effects: [Effect::HttpConnect].into_iter().collect(),
            bounds: [(Effect::HttpConnect, vec![scope])].into_iter().collect(),
            limits: crate::benitoite::limits::ReportLimits {
                overall: None,
                targets: Vec::new(),
                present: false,
            },
            shell_reference: false,
            sources: Vec::new(),
        };
        let remembered = |bounds| ConfirmedEffects {
            bounds,
            limits: Default::default(),
            entry_form: None,
        };

        let narrow = endpoint("api.example.com", 443)?;
        let remembered_narrow = remembered(vec![atom(narrow.clone())]);
        assert_eq!(
            named_endpoints(&report(narrow.clone()), Some(&remembered_narrow), None),
            vec![narrow.clone()]
        );
        // 一回限りの集合でも名指しになる。
        assert_eq!(
            named_endpoints(&report(narrow.clone()), None, Some(&remembered_narrow)),
            vec![narrow.clone()]
        );
        // 報告の全対象の原子は名指しにしない。
        assert!(named_endpoints(&report(Scope::All), Some(&remembered_narrow), None).is_empty());
        // 記憶の全対象の原子だけでは、狭い報告の原子を名指しにしない。
        let remembered_all = remembered(vec![atom(Scope::All)]);
        assert!(named_endpoints(&report(narrow.clone()), Some(&remembered_all), None).is_empty());
        // 覆わない原子は残さない。
        let other = endpoint("other.example.com", 443)?;
        assert!(
            named_endpoints(
                &report(narrow.clone()),
                Some(&remembered(vec![atom(other)])),
                None
            )
            .is_empty()
        );
        // `--allow` の一回限りの集合は全対象だけなので、名指しにならない。
        let allowed = ConfirmedEffects::facts_all_names(&ApprovalFacts {
            effects: vec!["Http.Connect".into()],
            ..ApprovalFacts::default()
        });
        assert!(named_endpoints(&report(narrow), None, Some(&allowed)).is_empty());
        // Http.Connect 以外の原子は使わない。
        let write = BoundFact {
            name: Effect::FileWrite,
            scope: Scope::All,
            added: false,
        };
        assert!(
            named_endpoints(
                &report(endpoint("api.example.com", 443)?),
                Some(&remembered(vec![EffectBound {
                    name: write.name,
                    scope: write.scope,
                }])),
                None
            )
            .is_empty()
        );
        Ok(())
    }

    // 関門: 非対話で Approved のとき、未読が 1 件以上なら、エフェクトの判定より先に
    // unread_imports_denied で断る（gamou の道具の層の守り）。
    #[test]
    fn noninteractive_approved_with_unread_is_denied_before_the_effect_check()
    -> Result<(), Box<dyn std::error::Error>> {
        let id = crate::session::SessionId::generate(SystemTime::now())?;
        let root = std::env::temp_dir().join(format!("bh-run-unread-{id}"));
        std::fs::create_dir(&root)?;
        let spill = root.join("spill");
        std::fs::create_dir(&spill)?;
        let mut context = context(&root, &spill)?;
        context.noninteractive = true;
        let stop = AtomicBool::new(false);
        let confirmed = BTreeMap::new();
        let domains = BTreeSet::new();
        let path = context.project.real_path().join("main.bnt");
        let out = execute_script(
            &context,
            &serde_json::json!({"path": "main.bnt"}),
            ScriptPath {
                real: &path,
                display: "main.bnt",
                entry_form: EntryForm::SingleFile,
            },
            ApprovalStatus::Approved,
            Invocation {
                call_id: "test",
                cancelled: &stop,
                confirmed_effects: &confirmed,
                call_approved_effects: None,
                session_domains: &domains,
            },
            120,
            false,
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
