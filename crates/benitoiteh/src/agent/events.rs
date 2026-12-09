//! 画面と exec に渡すイベント（設計書 01-01「Events」、実装プラン P1-09）。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::approval::{ApprovalFacts, ApprovalKind, ApprovalOutcome};
use crate::provider::{FinishReason, ProviderError, Usage};
use crate::session::{
    ApprovalPhase, CompactionReason, Record, RecordedMode, RecordedPlugin, RecordedSkill,
    SkippedInstruction,
};

/// 一連の処理の終了状態。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// 道具を呼ばない応答で終わった。
    Completed,
    /// 提供者の誤りや上限で終わった。
    Failed,
    /// 利用者が取り消した。
    Cancelled,
}

impl Outcome {
    /// 記録と終了状態の判定で使う綴り。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// 一連の処理の終了理由の分類。英語の診断文を解析せずに ACP の `stopReason` 等を判定する
/// （設計書 05-03「Receiving requests and stop reasons」）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StopReason {
    /// 道具を呼ばない応答で正常に終わった。
    Completed,
    /// 利用者またはクライアントが取り消した。
    Cancelled,
    /// 一連の処理の番の数の上限（`max_turns`）に達した。
    MaxTurns,
    /// 一連の処理のトークンの量の上限（`max_run_tokens`）に達した。
    MaxRunTokens,
    /// そのほかの失敗（提供者の誤り、拒否、検査と修正の上限、子孫の残りなど）。
    Failed { kind: &'static str, message: String },
}

/// JSON Lines と画面に共通のイベント。記録では差分を除き、応答全体を別途残す。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    /// 送り先と送る内容の通知。
    SessionStart {
        /// この段の圧縮の実効値。旧イベントにはない。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        compaction: Option<crate::session::RecordedCompaction>,
        /// この段の完了の促し。新しいイベントでは無効も明示する。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        completion_check: Option<bool>,
        session_id: String,
        #[serde(default)]
        resumed: bool,
        #[serde(default)]
        base_url: Option<String>,
        #[serde(default)]
        system_prompt_sha256: Option<String>,
        #[serde(default)]
        tools_sha256: Option<String>,
        mode: RecordedMode,
        provider: String,
        model: String,
        host: String,
        benitoiteh_version: String,
        notice: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        instruction_files: Vec<PathBuf>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        skipped_instructions: Vec<SkippedInstruction>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        plugins: Vec<RecordedPlugin>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        skipped_plugins: Vec<SkippedInstruction>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        plugin_notices: Vec<SkippedInstruction>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        skills: Vec<RecordedSkill>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        skipped_skills: Vec<SkippedInstruction>,
    },
    /// 操縦を会話に加えた。
    Steered { text: String },
    /// 新しく作ったプロジェクトへ切り替える。
    ProjectDirChanged { project_dir: PathBuf },
    /// 番の開始。
    TurnStart { turn: u64 },
    /// 応答の文の差分。
    TextDelta { turn: u64, text: String },
    /// 推論の文の差分。
    ReasoningDelta { turn: u64, text: String },
    /// 受け取りを終えた呼び出し。
    ToolCall {
        turn: u64,
        call_id: String,
        name: String,
        arguments: Value,
    },
    /// 実行前の確認。
    ApprovalRequest {
        call_id: String,
        kind: ApprovalKind,
        facts: ApprovalFacts,
        justification: Option<String>,
        summary: String,
        user_message: Option<String>,
    },
    /// 確認の答え。
    ApprovalResult {
        call_id: String,
        kind: ApprovalKind,
        facts: ApprovalFacts,
        justification: Option<String>,
        summary: String,
        decision: ApprovalOutcome,
        user_message: Option<String>,
    },
    /// 画面用の一行の結果。記録には LLM に返す結果全体を残す。
    ToolResult {
        turn: u64,
        call_id: String,
        name: String,
        is_error: bool,
        summary: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        screen: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        display: Option<String>,
    },
    /// 番の終了。
    TurnEnd {
        turn: u64,
        finish_reason: FinishReason,
        usage: Usage,
    },
    /// 圧縮による会話の置き換え。
    Compaction {
        reason: CompactionReason,
        summarized_items: usize,
        kept_items: usize,
        /// この圧縮の要約の要求とやり直しだけの使用量。集計済みなので再加算しない。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        usage: Option<Usage>,
        /// 再構築前に選んだ範囲の見積もり。推論を除いた送信量より多くなりうる。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kept_estimate: Option<u64>,
        estimate_before: u64,
        estimate_after: u64,
    },
    /// すでに保存した時点。不完全な理由も画面に示す。
    Checkpoint {
        checkpoint: crate::rewind::Checkpoint,
    },
    /// まだ示していなかったハードリンクのパス。
    HardLinks {
        #[serde(with = "super::event_paths")]
        paths: Vec<PathBuf>,
    },
    /// 道具の結果に、下のディレクトリの指示のファイルを添えた（設計書 01-04「Instruction files in subdirectories」）。
    NestedInstructions {
        call_id: String,
        #[serde(with = "super::event_paths")]
        paths: Vec<PathBuf>,
        skipped: Vec<crate::session::SkippedInstruction>,
    },
    /// 画像を除いた要求の送り直しが通った。
    ImagesRemoved { results: Vec<String> },
    /// 圧縮の前に、道具の結果を頭と尾だけにした（設計書 01-04「Pruning tool results」）。
    ToolResultsPruned {
        /// 刈り込んだ道具の結果の内部の ID。
        results: Vec<String>,
        /// 除いた文字の数。
        removed_chars: u64,
        estimate_before: u64,
        estimate_after: u64,
    },
    /// 同じ要求のやり直し。
    Retry {
        attempt: u64,
        delay_ms: u64,
        reason: ProviderError,
    },
    /// 秘密を含まない診断。
    Error { kind: String, message: String },
    /// 一連の処理の終了。
    SessionEnd { outcome: Outcome, reason: String },
}

impl AgentEvent {
    pub(super) fn record(&self) -> Option<Record> {
        Some(match self {
            Self::SessionStart {
                compaction,
                completion_check,
                session_id,
                resumed,
                base_url,
                system_prompt_sha256,
                tools_sha256,
                mode,
                provider,
                model,
                host,
                benitoiteh_version,
                notice,
                instruction_files,
                skipped_instructions,
                plugins,
                skipped_plugins,
                plugin_notices,
                skills,
                skipped_skills,
            } => Record::SessionStart {
                compaction: *compaction,
                completion_check: *completion_check,
                session_id: session_id.clone(),
                resumed: *resumed,
                base_url: base_url.clone(),
                system_prompt_sha256: system_prompt_sha256.clone(),
                tools_sha256: tools_sha256.clone(),
                mode: *mode,
                provider: provider.clone(),
                model: model.clone(),
                host: host.clone(),
                benitoiteh_version: benitoiteh_version.clone(),
                notice: notice.clone(),
                instruction_files: instruction_files.clone(),
                skipped_instructions: skipped_instructions.clone(),
                plugins: plugins.clone(),
                skipped_plugins: skipped_plugins.clone(),
                plugin_notices: plugin_notices.clone(),
                skills: skills.clone(),
                skipped_skills: skipped_skills.clone(),
            },
            Self::ProjectDirChanged { project_dir } => Record::ProjectDirChanged {
                project_dir: project_dir.clone(),
            },
            Self::TurnStart { turn } => Record::TurnStart { turn: *turn },
            Self::TurnEnd {
                turn,
                finish_reason,
                usage,
            } => Record::TurnEnd {
                turn: *turn,
                finish_reason: finish_reason.clone(),
                usage: usage.clone(),
            },
            Self::ApprovalRequest {
                call_id,
                kind,
                facts,
                justification,
                summary,
                user_message,
            } => Record::Approval {
                phase: ApprovalPhase::Request,
                id: call_id.clone(),
                tool_id: call_id.clone(),
                request: Some(summary.clone()),
                outcome: None,
                kind: Some(*kind),
                facts: facts.clone(),
                justification: justification.clone(),
                user_message: user_message.clone(),
            },
            Self::ApprovalResult {
                call_id,
                summary,
                decision,
                kind,
                facts,
                justification,
                user_message,
            } => Record::Approval {
                phase: ApprovalPhase::Result,
                id: call_id.clone(),
                tool_id: call_id.clone(),
                request: Some(summary.clone()),
                outcome: Some(*decision),
                kind: Some(*kind),
                facts: facts.clone(),
                justification: justification.clone(),
                user_message: user_message.clone(),
            },
            Self::ImagesRemoved { .. }
            | Self::ToolResultsPruned { .. }
            | Self::NestedInstructions { .. } => return None,
            Self::Retry {
                attempt,
                delay_ms,
                reason,
            } => Record::Retry {
                attempt: *attempt,
                delay_ms: *delay_ms,
                error: reason.clone(),
            },
            Self::Error { kind, message } => Record::Error {
                kind: kind.clone(),
                message: message.clone(),
            },
            Self::SessionEnd { outcome, reason } => Record::SessionEnd {
                outcome: outcome.as_str().into(),
                reason: reason.clone(),
            },
            Self::Steered { .. }
            | Self::TextDelta { .. }
            | Self::ReasoningDelta { .. }
            | Self::ToolCall { .. }
            | Self::ToolResult { .. }
            | Self::Compaction { .. }
            | Self::Checkpoint { .. }
            | Self::HardLinks { .. } => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // bash の実装前でも、イベントと記録の公開の形が事実と説明を混ぜないことを固定する。
    #[test]
    fn approval_events_record_facts_justification_and_user_message_separately()
    -> Result<(), serde_json::Error> {
        let facts = ApprovalFacts {
            command: Some("cargo test".into()),
            cwd: Some("/project".into()),
            path: None,
            sandbox_policy: Some("workspace-write".into()),
            ..ApprovalFacts::default()
        };
        for event in [
            AgentEvent::ApprovalRequest {
                call_id: "call".into(),
                kind: ApprovalKind::Escalate,
                facts: facts.clone(),
                justification: Some("Needs network".into()),
                summary: "Run cargo test".into(),
                user_message: None,
            },
            AgentEvent::ApprovalResult {
                call_id: "call".into(),
                kind: ApprovalKind::Escalate,
                facts,
                justification: Some("Needs network".into()),
                summary: "Run cargo test".into(),
                decision: ApprovalOutcome::DeniedWithMessage,
                user_message: Some("Stay offline".into()),
            },
        ] {
            let value = serde_json::to_value(&event)?;
            let record = serde_json::to_value(event.record())?;
            for output in [value, record] {
                assert_eq!(output.get("kind"), Some(&json!("escalate")));
                assert_eq!(
                    output.get("facts"),
                    Some(
                        &json!({"command":"cargo test","cwd":"/project","path":null,"sandbox_policy":"workspace-write", "url":null, "domain":null})
                    )
                );
                assert_eq!(output.get("justification"), Some(&json!("Needs network")));
                assert_eq!(
                    output.get("user_message"),
                    Some(&if matches!(event, AgentEvent::ApprovalResult { .. }) {
                        json!("Stay offline")
                    } else {
                        json!(null)
                    })
                );
            }
        }
        Ok(())
    }

    // 関門: 事実の欄を足したときに、古い記録の JSON と、空のときの exec の出力を変えない。
    #[test]
    fn effect_bounds_and_limits_are_optional_and_round_trip() -> Result<(), serde_json::Error> {
        use crate::benitoite::bounds::{BoundFact, Family, Host, HostIp, HostIpKind, Scope};
        use crate::benitoite::limits::{FieldLimit, Limits};
        let old = json!({"command":null,"cwd":null,"path":null,"sandbox_policy":null,"url":null,"domain":null});
        let facts: ApprovalFacts = serde_json::from_value(old.clone())?;
        assert!(facts.bounds.is_empty());
        assert!(facts.limits.is_empty());
        assert_eq!(
            facts.entry_form,
            crate::benitoite::report::EntryForm::SingleFile
        );
        let value = serde_json::to_value(&facts)?;
        assert!(value.get("bounds").is_none());
        assert!(value.get("limits").is_none());
        // 単一ファイルの入口では、入口の形の欄を exec の JSON に出さない。
        assert!(value.get("entry_form").is_none());

        let mut limits = Limits::default();
        *limits.field_mut(crate::benitoite::limits::LimitKind::WasmMemory) = FieldLimit::Value {
            value: "4GiB".into(),
            bytes: Some(4_294_967_296),
            fuel: None,
            source: "entryPackage".into(),
            grown: true,
        };
        let facts = ApprovalFacts {
            effects: vec!["File.Read".into()],
            bounds: vec![
                BoundFact {
                    name: crate::benitoite::Effect::FileRead,
                    scope: Scope::PathTree {
                        path: "/data".into(),
                    },
                    added: true,
                },
                BoundFact {
                    name: crate::benitoite::Effect::HttpConnect,
                    scope: Scope::Endpoint {
                        host: Host::Ip(HostIp {
                            kind: HostIpKind::Exact,
                            family: Family::V4,
                            address: "192.0.2.1".into(),
                            prefix_length: None,
                        }),
                        ports: crate::benitoite::bounds::Ports {
                            minimum: 443,
                            maximum: 443,
                        },
                    },
                    added: false,
                },
            ],
            limits: vec![limits.clone()],
            ..ApprovalFacts::default()
        };
        let value = serde_json::to_value(&facts)?;
        assert_eq!(value.pointer("/bounds/0/name"), Some(&json!("File.Read")));
        assert_eq!(
            value.pointer("/bounds/0/scope/kind"),
            Some(&json!("pathTree"))
        );
        assert_eq!(
            value.pointer("/bounds/1/scope/host/family"),
            Some(&json!("v4"))
        );
        assert_eq!(
            value.pointer("/limits/0/wasm_memory/state"),
            Some(&json!("value"))
        );
        assert_eq!(
            value.pointer("/limits/0/wasm_memory/grown"),
            Some(&json!(true))
        );
        let back: ApprovalFacts = serde_json::from_value(value)?;
        assert_eq!(back, facts);
        Ok(())
    }
}
