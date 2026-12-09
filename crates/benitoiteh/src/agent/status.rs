//! 対話のコマンドへ認証情報を含まない状態の写しを渡す（設計書 05-02「Commands starting with `/`」）。

use super::{Agent, AgentError};
use crate::config::{Approval, Mode, Sandbox};
use crate::session::{Record, RecordedPlugin, RecordedSkill, SkippedInstruction};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// 設定を読み直しても置き換えない、解決済みの安全設定（実装プラン P4-08）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionSafety {
    pub network: bool,
    /// 通信を中継にだけ通す（設計書 03-02「Network relay」）。
    pub network_proxy: bool,
    /// プロジェクトとセッションの一時領域を除く、追加の書ける場所。
    pub writable_roots: Vec<PathBuf>,
    pub allowed_programs: Vec<PathBuf>,
    pub scratch_auto_effects: Vec<String>,
    /// 評価で使う、手元の `127.0.0.1` の一つのポートへの中継の例外（設計書 03-02「Network relay」）。
    /// 利用者の設定か `exec` の引数で指定した値を、枝分けと `/new` の間で固定する。
    pub relay_loopback_port: Option<u16>,
}

/// プロジェクトの信頼の決定と、決めたときに信頼を要した置き場所
/// （探す範囲の根からの相対のパス）。同じ画面の次のセッションが、置き場所の増加を照らす
/// （設計書 03-01「Project trust」）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectTrust {
    pub root: PathBuf,
    pub trusted: bool,
    pub locations: BTreeSet<PathBuf>,
}

/// セッションの設定と文脈。使用量はプロセス内の働き手が別に集計する。
#[derive(Clone, Debug)]
pub struct AgentStatus {
    pub session_id: String,
    pub mode: Mode,
    pub project: PathBuf,
    pub provider: String,
    pub model: String,
    pub host: String,
    pub sandbox: Sandbox,
    pub sandbox_disabled: bool,
    pub approval: Approval,
    pub benitoite_path: Option<PathBuf>,
    pub benitoite_version: Option<String>,
    pub safety: SessionSafety,
    pub estimate: u64,
    pub context_window: Option<u64>,
    pub instruction_files: Vec<PathBuf>,
    pub skipped_instructions: Vec<SkippedInstruction>,
    pub plugins: Vec<RecordedPlugin>,
    pub skipped_plugins: Vec<SkippedInstruction>,
    pub plugin_notices: Vec<SkippedInstruction>,
    pub skills: Vec<RecordedSkill>,
    pub skipped_skills: Vec<SkippedInstruction>,
    /// 信頼を要する資源があったときの、探す範囲の根と決定と置き場所。
    pub project_trust: Option<ProjectTrust>,
}

impl Agent {
    /// 端末の表示用にホストだけを残し、接続の URL やキーを渡さない。
    pub fn status(&self) -> AgentStatus {
        AgentStatus {
            session_id: self.session.id().to_string(),
            mode: self.config.mode,
            project: self.project_dir().to_owned(),
            provider: self.config.destination.provider.clone(),
            model: self.config.destination.model.clone(),
            host: self
                .config
                .destination
                .base_url
                .parse::<crate::http::Uri>()
                .ok()
                .and_then(|uri| uri.host().map(str::to_owned))
                .unwrap_or_default(),
            sandbox: self.approval_policy.sandbox,
            sandbox_disabled: !self.approval_policy.sandboxed
                && self.approval_policy.sandbox != Sandbox::DangerFullAccess,
            approval: self.approval_policy.approval,
            benitoite_version: self
                .tool_context
                .benitoite
                .as_ref()
                .map(|processor| processor.version.clone()),
            benitoite_path: self
                .tool_context
                .benitoite
                .as_ref()
                .map(|processor| processor.path.clone()),
            safety: self.session_safety.clone(),
            estimate: self.context_estimate(),
            context_window: self.context_window(),
            instruction_files: self
                .environment
                .project_instructions()
                .iter()
                .map(|file| file.path.clone())
                .collect(),
            skipped_instructions: self.environment.skipped_instructions().to_vec(),
            plugins: self.environment.skills().plugins.clone(),
            skipped_plugins: self.environment.skills().skipped_plugins.clone(),
            plugin_notices: self.environment.skills().plugin_notices.clone(),
            skills: self.environment.skills().recorded(),
            skipped_skills: self.environment.skills().skipped.clone(),
            project_trust: self.project_trust.clone(),
        }
    }

    /// 起動側が実パスで検査した値を、次の /new へ渡すために保持する。
    pub fn with_session_safety(mut self, safety: SessionSafety) -> Self {
        self.session_safety = safety;
        self
    }

    /// 新しいセッションの準備が済んだ後だけ、前の記録を閉じる。
    pub fn end(&mut self, reason: &str) -> Result<(), AgentError> {
        self.writer.append(&Record::SessionEnd {
            outcome: super::text::SESSION_COMPLETED.into(),
            reason: reason.to_owned(),
        })?;
        Ok(())
    }
}
