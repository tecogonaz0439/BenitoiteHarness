//! `AcpApprover`、確認の台帳、および `session/request_permission` の組み立てと応答の解釈
//! （設計書 03-03、05-03「Pre-run confirmation (`session/request_permission`)」）。

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};

use serde_json::{Value, json};

use crate::approval::{
    ApprovalAnswer, ApprovalKind, ApprovalOutcome, ApprovalPrompt, ApprovalRecord, Approver,
    WakeCallback,
};
use crate::ui::tui::{approval_fact_entries, sanitize_fact_text};

use super::text;

/// プロセス内で単調増加し再利用しない確認の要求 ID の連番（設計書 05-03）。
static NEXT_PERMISSION_ID: AtomicU64 = AtomicU64::new(1);

const OPT_ALLOW_ONCE: &str = "allow-once";
const OPT_ALLOW_SESSION: &str = "allow-session";
const OPT_REJECT_ONCE: &str = "reject-once";

/// ACP クライアントへ確認の要求を仲介する受け手。
/// `Agent::with_approver` と `Agent::connect_network_prompts` の両方へ同じ口を繋ぐ。
pub struct AcpApprover {
    requests: Sender<ApprovalPrompt>,
    wake: Option<WakeCallback>,
}

impl AcpApprover {
    /// 確認の受け手と主スレッド側の受信口を作る。
    pub fn channel() -> (Self, Receiver<ApprovalPrompt>) {
        let (requests, receiver) = mpsc::channel();
        (
            Self {
                requests,
                wake: None,
            },
            receiver,
        )
    }

    /// 確認を送った直後に主スレッドを起こす通知先を添える。
    pub fn with_wake(mut self, wake: WakeCallback) -> Self {
        self.wake = Some(wake);
        self
    }

    /// `NetworkGate`（通信の中継）の確認も同じ台帳へ繋ぐための送信口。
    pub fn prompts(&self) -> Sender<ApprovalPrompt> {
        self.requests.clone()
    }

    /// 通信の中継から主スレッドを起こす通知先。
    pub fn wake(&self) -> Option<WakeCallback> {
        self.wake.as_ref().map(Arc::clone)
    }
}

impl Approver for AcpApprover {
    fn approve(&mut self, request: &ApprovalRecord) -> ApprovalAnswer {
        let (reply, response) = mpsc::sync_channel(1);
        let sent = self
            .requests
            .send(ApprovalPrompt {
                request: request.clone(),
                reply,
            })
            .is_ok();
        if sent && let Some(wake) = &self.wake {
            wake();
        }
        if sent && let Ok(answer) = response.recv() {
            return answer;
        }
        ApprovalAnswer::new(ApprovalOutcome::Cancelled, None)
    }
}

struct PendingPermission {
    session_id: String,
    generation: u64,
    kind: ApprovalKind,
    presented_options: Vec<&'static str>,
    reply: SyncSender<ApprovalAnswer>,
}

/// 主スレッドが単一の持ち主として管理する保留中の確認の台帳（設計書 05-03）。
#[derive(Default)]
pub(super) struct PermissionLedger {
    pending: BTreeMap<String, PendingPermission>,
}

impl PermissionLedger {
    /// 新しい確認要求を台帳へ登録し、単調増加の要求 ID と `session/request_permission` の params を返す。
    pub(super) fn register(
        &mut self,
        session_id: &str,
        generation: u64,
        prompt: ApprovalPrompt,
    ) -> (String, Value) {
        let number = NEXT_PERMISSION_ID.fetch_add(1, Ordering::Relaxed);
        let request_id = format!("bh-perm-{number}");
        let options = permission_options(&prompt.request);
        let presented_options = options.iter().map(|opt| opt.id).collect::<Vec<_>>();
        let params = build_permission_params(session_id, &prompt.request, &options);
        self.pending.insert(
            request_id.clone(),
            PendingPermission {
                session_id: session_id.to_owned(),
                generation,
                kind: prompt.request.kind,
                presented_options,
                reply: prompt.reply,
            },
        );
        (request_id, params)
    }

    /// クライアントからの JSON-RPC 応答を台帳と照合し、保留中の要求へ反映する。
    /// 保留のない ID への遅延・重複応答は無視する（設計書 05-03）。
    pub(super) fn resolve(
        &mut self,
        active_session_id: Option<&str>,
        current_generation: u64,
        id: &Value,
        result: Option<&Value>,
        error: Option<&Value>,
    ) {
        let Some(request_id) = id.as_str() else {
            return;
        };
        let Some(entry) = self.pending.remove(request_id) else {
            return;
        };
        if active_session_id != Some(entry.session_id.as_str())
            || entry.generation != current_generation
        {
            let _sent = entry
                .reply
                .send(ApprovalAnswer::new(ApprovalOutcome::Cancelled, None));
            return;
        }
        let answer = parse_permission_response(&entry, result, error);
        let _sent = entry.reply.send(answer);
    }

    /// 保留中の全確認（通常確認と通信確認）を即時に Cancelled で完了させ、台帳を空にする
    /// （設計書 05-03「Thread structure and shutdown procedure」の段 2）。
    pub(super) fn cancel_all(&mut self) {
        let entries = std::mem::take(&mut self.pending);
        for (_, entry) in entries {
            let _sent = entry
                .reply
                .send(ApprovalAnswer::new(ApprovalOutcome::Cancelled, None));
        }
    }
}

struct OptionSpec {
    id: &'static str,
    name: &'static str,
    kind: &'static str,
}

/// 設計書 05-03「2. Table of options and remembered scopes by confirmation kind」に従い選択肢を決める。
fn permission_options(request: &ApprovalRecord) -> Vec<OptionSpec> {
    let allow_session = match request.kind {
        ApprovalKind::Effects | ApprovalKind::TestEffects => {
            !request.facts.agents_write && request.facts.unread_imports == 0
        }
        ApprovalKind::Command | ApprovalKind::WebFetch => !request.facts.agents_write,
        ApprovalKind::Network => true,
        ApprovalKind::Escalate
        | ApprovalKind::WriteScope
        | ApprovalKind::CreateProject
        | ApprovalKind::PackageUpdate => false,
    };
    let allow_once_name = if request.kind == ApprovalKind::Network {
        if request.facts.restricted_network {
            text::OPTION_ALLOW_RUN
        } else {
            text::OPTION_ALLOW_COMMAND
        }
    } else {
        text::OPTION_ALLOW_ONCE
    };
    let allow_session_name = if request.kind == ApprovalKind::Network {
        text::OPTION_ALLOW_DOMAIN_SESSION
    } else {
        text::OPTION_ALLOW_SESSION
    };
    let mut options = vec![OptionSpec {
        id: OPT_ALLOW_ONCE,
        name: allow_once_name,
        kind: "allow_once",
    }];
    if allow_session {
        options.push(OptionSpec {
            id: OPT_ALLOW_SESSION,
            name: allow_session_name,
            kind: "allow_always",
        });
    }
    options.push(OptionSpec {
        id: OPT_REJECT_ONCE,
        name: text::OPTION_DECLINE,
        kind: "reject_once",
    });
    options
}

/// 確認要求の `toolCall.kind`。T3Code で自動承認される read・search・think は絶対に使わない
/// （設計書 05-03「Pre-run confirmation (`session/request_permission`)」）。
fn permission_tool_kind(kind: ApprovalKind) -> &'static str {
    match kind {
        ApprovalKind::Effects
        | ApprovalKind::TestEffects
        | ApprovalKind::Command
        | ApprovalKind::Escalate => "execute",
        ApprovalKind::WriteScope | ApprovalKind::CreateProject | ApprovalKind::PackageUpdate => {
            "edit"
        }
        ApprovalKind::WebFetch | ApprovalKind::Network => "fetch",
    }
}

/// `benitoiteh` が確かめた事実の全文を組み立てる。LLM の `justification` は一切含めない
/// （設計書 05-03「Pre-run confirmation (`session/request_permission`)」）。
pub(super) fn format_permission_facts(request: &ApprovalRecord) -> String {
    let title = text::permission_title(request);
    let mut lines = vec![title.to_owned()];
    let mut entries = approval_fact_entries(request);
    if request.kind == ApprovalKind::Escalate {
        entries.push((text::SCOPE_LABEL, text::ESCALATE_SCOPE.to_owned()));
    }
    if request.kind == ApprovalKind::Network
        && let Some(domain) = request.facts.domain.as_deref()
    {
        entries.push((
            text::SCOPE_LABEL,
            if request.facts.restricted_network {
                text::restricted_network_scope(domain)
            } else {
                text::network_scope(domain)
            },
        ));
    }
    for (label, value) in entries {
        lines.push(format!("{label}:"));
        let sanitized = sanitize_fact_text(&value);
        for line in sanitized.split('\n') {
            lines.push(format!("  {line}"));
        }
    }
    lines.join("\n")
}

fn build_permission_params(
    session_id: &str,
    request: &ApprovalRecord,
    options: &[OptionSpec],
) -> Value {
    let title = text::permission_title(request);
    let full_facts = format_permission_facts(request);
    let options_json = options
        .iter()
        .map(|opt| {
            json!({
                "optionId": opt.id,
                "name": opt.name,
                "kind": opt.kind,
            })
        })
        .collect::<Vec<_>>();
    // T3Code の承認カードは rawInput.command を最優先で表示するため、
    // 事実の全文を rawInput.command と content の両方に入れる（設計書 05-03）。
    json!({
        "sessionId": session_id,
        "toolCall": {
            "toolCallId": request.call_id,
            "title": title,
            "kind": permission_tool_kind(request.kind),
            "status": "pending",
            "rawInput": {
                "command": full_facts,
            },
            "content": [
                {
                    "type": "content",
                    "content": {
                        "type": "text",
                        "text": full_facts,
                    }
                }
            ]
        },
        "options": options_json,
    })
}

fn parse_permission_response(
    entry: &PendingPermission,
    result: Option<&Value>,
    error: Option<&Value>,
) -> ApprovalAnswer {
    if error.is_some() {
        return ApprovalAnswer::new(ApprovalOutcome::Denied, None);
    }
    let Some(outcome_obj) = result
        .and_then(|value| value.get("outcome"))
        .and_then(Value::as_object)
    else {
        return ApprovalAnswer::new(ApprovalOutcome::Denied, None);
    };
    match outcome_obj.get("outcome").and_then(Value::as_str) {
        Some("cancelled") => ApprovalAnswer::new(ApprovalOutcome::Cancelled, None),
        Some("selected") => {
            let Some(option_id) = outcome_obj.get("optionId").and_then(Value::as_str) else {
                return ApprovalAnswer::new(ApprovalOutcome::Denied, None);
            };
            // 未提示の optionId（一回限りの確認に対する allow-session など）は拒否にする（設計書 05-03）。
            if !entry.presented_options.contains(&option_id) {
                return ApprovalAnswer::new(ApprovalOutcome::Denied, None);
            }
            match option_id {
                OPT_ALLOW_ONCE => match entry.kind {
                    ApprovalKind::Effects | ApprovalKind::TestEffects => {
                        ApprovalAnswer::approved_once()
                    }
                    ApprovalKind::Command
                    | ApprovalKind::Escalate
                    | ApprovalKind::WriteScope
                    | ApprovalKind::CreateProject
                    | ApprovalKind::PackageUpdate
                    | ApprovalKind::WebFetch
                    | ApprovalKind::Network => ApprovalAnswer::new(ApprovalOutcome::Approved, None),
                },
                OPT_ALLOW_SESSION => match entry.kind {
                    ApprovalKind::Effects | ApprovalKind::TestEffects => {
                        ApprovalAnswer::new(ApprovalOutcome::Approved, None)
                    }
                    ApprovalKind::Command | ApprovalKind::WebFetch | ApprovalKind::Network => {
                        ApprovalAnswer::new(ApprovalOutcome::ApprovedForSession, None)
                    }
                    ApprovalKind::Escalate
                    | ApprovalKind::WriteScope
                    | ApprovalKind::CreateProject
                    | ApprovalKind::PackageUpdate => {
                        ApprovalAnswer::new(ApprovalOutcome::Denied, None)
                    }
                },
                OPT_REJECT_ONCE => ApprovalAnswer::new(ApprovalOutcome::Denied, None),
                _ => ApprovalAnswer::new(ApprovalOutcome::Denied, None),
            }
        }
        _ => ApprovalAnswer::new(ApprovalOutcome::Denied, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 関門: ACP の承認カードだけ範囲と上限が抜けると、TUI と同じ事実を示せない。
    #[test]
    fn permission_facts_include_ranges_and_limits_like_the_tui() {
        use crate::benitoite::bounds::{BoundFact, Scope};
        use crate::benitoite::limits::{FieldLimit, LimitKind, Limits};
        let mut limits = Limits::default();
        *limits.field_mut(LimitKind::WasmMemory) = FieldLimit::Value {
            value: "4GiB".into(),
            bytes: Some(4_294_967_296),
            fuel: None,
            source: "entryPackage".into(),
            grown: true,
        };
        let request = ApprovalRecord {
            call_id: "call".into(),
            kind: ApprovalKind::Effects,
            facts: crate::approval::ApprovalFacts {
                targets: vec!["/project/main.bnt".into()],
                effects: vec!["File.Read".into()],
                bounds: vec![BoundFact {
                    name: crate::benitoite::Effect::FileRead,
                    scope: Scope::PathTree {
                        path: "/data".into(),
                    },
                    added: true,
                }],
                limits: vec![limits],
                ..crate::approval::ApprovalFacts::default()
            },
            justification: None,
            summary: "summary".into(),
            decision: None,
            user_message: None,
        };
        let text = format_permission_facts(&request);
        assert!(text.contains("/data/**"), "{text}");
        assert!(
            text.contains("+ wasm-memory 4GiB (package.bnt; default 64MiB)"),
            "{text}"
        );
        assert!(text.contains("Entry:\n  single file"), "{text}");
        let mut request = request;
        request.facts.entry_form = crate::benitoite::report::EntryForm::Project;
        assert!(
            format_permission_facts(&request).contains("Entry:\n  project"),
            "{request:?}"
        );
        // 選択肢の規則は変えない。
        let options = permission_options(&request);
        assert!(options.iter().any(|option| option.kind == "allow_always"));
    }

    // 関門: 制限モードの実行の中継の確認では、確かめる対象が実行であることが選択肢の名前から
    // 分かる。通常モードのコマンドの確認の名前は変えない（設計書 03-03「Network confirmation」）。
    #[test]
    fn network_options_name_the_run_only_in_restricted_mode() {
        let request = |restricted_network| ApprovalRecord {
            call_id: "call".into(),
            kind: ApprovalKind::Network,
            facts: crate::approval::ApprovalFacts {
                domain: Some("example.com".into()),
                command: Some("benitoite_run main.bnt".into()),
                cwd: Some("/project".into()),
                restricted_network,
                ..crate::approval::ApprovalFacts::default()
            },
            justification: None,
            summary: "summary".into(),
            decision: None,
            user_message: None,
        };
        let names = |restricted_network| {
            permission_options(&request(restricted_network))
                .into_iter()
                .map(|option| option.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(false),
            [
                "Allow for this command",
                "Allow domain for this session",
                "Decline",
            ]
        );
        assert_eq!(
            names(true),
            [
                "Allow for this run",
                "Allow domain for this session",
                "Decline",
            ]
        );
        for restricted_network in [false, true] {
            let ids = permission_options(&request(restricted_network))
                .into_iter()
                .map(|option| option.id)
                .collect::<Vec<_>>();
            assert_eq!(ids, ["allow-once", "allow-session", "reject-once"]);
        }
    }
}

#[cfg(test)]
mod package_update_tests {
    use super::*;

    // 関門: package.bnt の確認に、セッションの許可を出さず、編集の種類で事実を示す。
    #[test]
    fn package_update_offers_only_once_and_reject_and_names_the_diff() {
        let request = ApprovalRecord {
            call_id: "call".into(),
            kind: ApprovalKind::PackageUpdate,
            facts: crate::approval::ApprovalFacts {
                path: Some("/project/package.bnt".into()),
                packages: vec![crate::approval::PackageUpdateFact {
                    alias: "Text".into(),
                    package: "Words".into(),
                    hash_before: Some("sha256:".to_owned() + &"a".repeat(64)),
                    hash_after: "sha256:".to_owned() + &"b".repeat(64),
                    effects_recorded: true,
                    effects_unchanged: false,
                    effects: Vec::new(),
                    added_effects: vec!["Console.Write".into()],
                    removed_effects: vec!["File.Read".into()],
                    components: vec![
                        "/project/part.wasm (no imports)".into(),
                        "/project/other.wasm: bad".into(),
                    ],
                }],
                ..crate::approval::ApprovalFacts::default()
            },
            justification: None,
            summary: "summary".into(),
            decision: None,
            user_message: None,
        };
        let options = permission_options(&request);
        assert_eq!(
            options.iter().map(|option| option.kind).collect::<Vec<_>>(),
            ["allow_once", "reject_once"]
        );
        assert!(options.iter().all(|option| option.kind != "allow_always"));
        assert_eq!(permission_tool_kind(request.kind), "edit");
        let text = format_permission_facts(&request);
        assert!(text.contains("Update package.bnt?"), "{text}");
        assert!(text.contains("Dependencies:"), "{text}");
        assert!(text.contains("Text (package Words)"), "{text}");
        assert!(text.contains("+ Console.Write"), "{text}");
        assert!(text.contains("- File.Read"), "{text}");
        assert!(text.contains("components:"), "{text}");
        assert!(text.contains("other.wasm: bad"), "{text}");
        assert!(!text.contains("␠×"), "{text}");
        assert!(!text.contains('\u{1b}'), "{text}");
    }
}
