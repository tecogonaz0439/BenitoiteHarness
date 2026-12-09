//! 道具から独立した承認の判定と確認の受け手（設計書 03-03「Approval policy in normal mode」）。

mod interactive;
mod text;
pub use interactive::{ApprovalPrompt, InteractiveApprover, WakeCallback};
pub use text::AGENTS_WRITE_DENIED;

use crate::benitoite::bounds::{BoundFact, EffectBound, Scope};
use crate::benitoite::limits::{LimitMemory, Limits};
use crate::benitoite::report::EntryForm;
pub use crate::benitoite::report::{ApprovalSource, ContentHash};
use crate::config::{Approval, Sandbox};
pub use crate::session::ApprovalOutcome;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// 確認の分類。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalKind {
    /// 書ける場所の外、または守る場所への書き込み。
    WriteScope,
    /// サンドボックスの外への要求でないコマンド。
    Command,
    /// サンドボックスの外で動かすコマンド。
    Escalate,
    /// 新しいプロジェクトを作って切り替える。
    CreateProject,
    /// 処理系に依存の記録を更新させる（設計書 03-03「Other confirmations」）。
    PackageUpdate,
    /// ウェブのドメインの取得。
    WebFetch,
    /// スクリプトのエフェクトの確認。
    Effects,
    /// テストのエフェクトの確認。
    TestEffects,
    /// サンドボックスの中のコマンドの、ドメインへの通信（設計書 03-02「Network relay」）。
    Network,
}

/// ハーネスが確かめた操作の事実。LLM の説明とは別に渡す。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ApprovalFacts {
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
    pub command: Option<String>,
    pub cwd: Option<PathBuf>,
    pub path: Option<PathBuf>,
    pub sandbox_policy: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<PathBuf>,
    /// 処理系に渡した入口の形。既定は単一ファイルで、ファイルの入口では記録しない。
    #[serde(default, skip_serializing_if = "EntryForm::is_single_file")]
    pub entry_form: EntryForm,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added_effects: Vec<String>,
    /// 名前ごとの範囲の原子。記憶に覆われない原子には印を付ける。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bounds: Vec<BoundFact>,
    /// 対象ごとの実行の上限。確認の画面では対象のパスを並べず、道具の結果の行では解決した対象のパスを添える。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub limits: Vec<Limits>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shell_reference: bool,
    /// 制限モードの中継の確認か。画面の範囲の文を選ぶ（設計書 03-03「Network confirmation」）。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub restricted_network: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<ApprovalSource>,
    /// 読まない利用者のソースの件数。パスは画面に示さない。
    #[serde(default, skip_serializing_if = "is_zero")]
    pub unread_imports: usize,
    /// 制限モードで、承認後の再検査が使いうる OS の範囲。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restricted: Option<RestrictedFacts>,
    /// この一回で `.agents` に書く（設計書 03-03「Writes to .agents」）。覚えず、毎回確かめる。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub agents_write: bool,
    /// `package update` が更新する依存の、確認に要る差（設計書 03-03「Other confirmations」）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub packages: Vec<PackageUpdateFact>,
}

/// 更新する依存の別名と、確認の画面に示す差。値は処理系の出力に由来するので、
/// 示す側で `approval_fact_entries` と `sanitize_fact_text` を通す。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PackageUpdateFact {
    pub alias: String,
    pub package: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash_before: Option<String>,
    pub hash_after: String,
    /// 前のエフェクトの記録があったか。偽なら `effects` を今の集合として示す。
    pub effects_recorded: bool,
    /// 記録が変わらない（差が無い）か。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub effects_unchanged: bool,
    /// 前の記録が無いときの、今のエフェクトの集合。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added_effects: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed_effects: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<String>,
}

/// 確認したエフェクトの和に対応するサンドボックスの範囲（設計書 03-03）。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct RestrictedFacts {
    /// 書ける場所。最後の要素はセッションの一時ディレクトリ。
    pub writable: Vec<PathBuf>,
    /// 通信の方針。三つの値（通信なし・中継・IP のすべて）で示す（設計書 03-02「Restricted mode policy」）。
    #[serde(default)]
    pub network: crate::sandbox::RestrictedNetwork,
    /// 前の確認と今回の報告の和が Process.Run を含むか。
    #[serde(default)]
    pub process_run: bool,
    /// 前の確認と今回の報告の和が Http.Connect を含むか。Http.Listen だけで IP のすべてを
    /// 許すときも、接続先が限られないことを示すために使う（設計書 03-03「Confirmation in restricted mode」）。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub http_connect: bool,
    /// 制限モードの中継の評価の例外の口。確認の画面に示す（設計書 03-02「Network relay」）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay_loopback_port: Option<u16>,
    /// 処理系を先頭に置いた、許すプログラムの実のパス。
    pub programs: Vec<PathBuf>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// 起動時に選んだ方針と、実際のサンドボックスの有無。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ApprovalPolicy {
    pub approval: Approval,
    pub sandbox: Sandbox,
    pub sandboxed: bool,
}

/// 問い合わせの前にハーネスが決める扱い。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Decision {
    /// 確認なしで実行してよい。
    Allow,
    /// 利用者の答えを要する。
    Ask,
    /// 方針により実行しない。
    Deny,
}

/// 種類、方針、セッション内の完全一致の許可から扱いを決める。
pub fn decide(
    policy: &ApprovalPolicy,
    kind: ApprovalKind,
    facts: &ApprovalFacts,
    allowed: &BTreeSet<String>,
    domains: &BTreeSet<String>,
) -> Decision {
    let command = || match policy.approval {
        Approval::Untrusted => {
            if facts
                .command
                .as_ref()
                .is_some_and(|text| allowed.contains(text))
            {
                Decision::Allow
            } else {
                Decision::Ask
            }
        }
        Approval::OnRequest | Approval::Never => Decision::Allow,
    };
    match kind {
        ApprovalKind::CreateProject
        | ApprovalKind::PackageUpdate
        | ApprovalKind::Effects
        | ApprovalKind::TestEffects => match policy.approval {
            Approval::Never => Decision::Deny,
            Approval::OnRequest | Approval::Untrusted => Decision::Ask,
        },
        // 通信の中継は、ループを通さずに自分で決めてから尋ねる（設計書 03-02「Network relay」）。
        ApprovalKind::Network => match policy.approval {
            Approval::Never => Decision::Deny,
            Approval::OnRequest | Approval::Untrusted => Decision::Ask,
        },
        ApprovalKind::WebFetch => {
            if facts
                .domain
                .as_ref()
                .is_some_and(|domain| domains.contains(domain))
            {
                Decision::Allow
            } else if policy.approval == Approval::Never {
                Decision::Deny
            } else {
                Decision::Ask
            }
        }
        // danger-full-access でも .agents の下への書き込みは、下の通常の確認の枝へ回す
        // （設計書 03-03「Approval policy in normal mode」「Writes to .agents」）。
        ApprovalKind::WriteScope
            if policy.sandbox == Sandbox::DangerFullAccess && !facts.agents_write =>
        {
            Decision::Allow
        }
        ApprovalKind::Command => command(),
        ApprovalKind::Escalate
            if !policy.sandboxed || policy.sandbox == Sandbox::DangerFullAccess =>
        {
            command()
        }
        ApprovalKind::WriteScope | ApprovalKind::Escalate => match policy.approval {
            Approval::Untrusted | Approval::OnRequest => Decision::Ask,
            Approval::Never => Decision::Deny,
        },
    }
}

/// 制限モードの多重の守り。既存の通常モードの判定と同じ入口を共有する。
pub fn decide_in_mode(
    mode: crate::config::Mode,
    policy: &ApprovalPolicy,
    kind: ApprovalKind,
    facts: &ApprovalFacts,
    allowed: &BTreeSet<String>,
    domains: &BTreeSet<String>,
) -> Decision {
    // 制限モードの書く道具は、.agents の .bnt に書くときだけ確認を求める（設計書 03-03「Writes to .agents」）。
    let agents_write = kind == ApprovalKind::WriteScope && facts.agents_write;
    if mode == crate::config::Mode::Restricted
        && !agents_write
        && !matches!(
            kind,
            ApprovalKind::CreateProject
                | ApprovalKind::PackageUpdate
                | ApprovalKind::WebFetch
                | ApprovalKind::Effects
                | ApprovalKind::TestEffects
        )
    {
        Decision::Deny
    } else {
        decide(policy, kind, facts, allowed, domains)
    }
}

/// セッションで記憶した確認の範囲と上限。名前ごとの原子と、欄ごとの最大値を持つ。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ConfirmedEffects {
    pub bounds: Vec<EffectBound>,
    pub limits: LimitMemory,
    /// この集合を許した確認の入口の形。一回限りの集合では必ず入れる。
    pub entry_form: Option<EntryForm>,
}

impl ConfirmedEffects {
    /// 記憶した原子のどれかが、今回の原子を覆うか。
    pub fn covers(&self, atom: &EffectBound) -> bool {
        self.bounds
            .iter()
            .any(|remembered| remembered.name == atom.name && remembered.scope.covers(&atom.scope))
    }

    /// 今回の原子をすべて覆うか。
    pub fn covers_all(&self, atoms: &[EffectBound]) -> bool {
        atoms.iter().all(|atom| self.covers(atom))
    }

    /// 記憶した名前だけを取り出す。OS の方針は範囲で狭めない。
    pub fn names(&self) -> BTreeSet<crate::benitoite::Effect> {
        self.bounds.iter().map(|bound| bound.name).collect()
    }

    /// その名前の原子を記憶しているか。
    pub fn contains(&self, name: &crate::benitoite::Effect) -> bool {
        self.bounds.iter().any(|bound| bound.name == *name)
    }

    /// 名前のすべての対象として許した集合（非対話の `--allow` と `allow_once` の記憶）。
    pub fn all_names(names: &BTreeSet<crate::benitoite::Effect>) -> Self {
        let mut confirmed = Self::default();
        confirmed.add_all_names(names);
        confirmed
    }

    /// 名前のすべての対象を記憶へ足す。`--allow` は範囲を問わず、上限を記憶しない。
    pub fn add_all_names(&mut self, names: &BTreeSet<crate::benitoite::Effect>) {
        for name in names {
            let atom = EffectBound {
                name: *name,
                scope: Scope::All,
            };
            if !self.bounds.contains(&atom) {
                self.bounds.push(atom);
            }
        }
    }

    /// 事実の名前を全対象として、上限の値を添えた一回限りの集合。
    /// 非対話の `--allow` の再検査に渡す（上限は記憶に入れない）。
    pub fn facts_all_names(facts: &ApprovalFacts) -> Self {
        let bounds = facts
            .effects
            .iter()
            .filter_map(|name| crate::benitoite::Effect::from_name(name))
            .map(|name| EffectBound {
                name,
                scope: Scope::All,
            })
            .collect();
        Self {
            bounds,
            limits: facts_limits(facts),
            entry_form: Some(facts.entry_form),
        }
    }

    /// 事実の原子と上限の値だけからなる一回限りの集合。
    /// ACP の `allow_once` と、記憶に足せなかった確認の再検査に渡す。
    pub fn from_facts(facts: &ApprovalFacts) -> Self {
        let mut bounds: Vec<EffectBound> = facts
            .bounds
            .iter()
            .map(crate::benitoite::bounds::BoundFact::atom)
            .collect();
        add_missing_fact_names(&mut bounds, facts);
        Self {
            bounds,
            limits: facts_limits(facts),
            entry_form: Some(facts.entry_form),
        }
    }

    /// 対話で確認した原子と上限を記憶へ足す。上限の数に収まらなければ足さずに `false`。
    ///
    /// 記憶を全対象へ畳まない。利用者が一度も見ていない範囲を許さないためである。
    pub fn absorb_facts(&mut self, facts: &ApprovalFacts) -> bool {
        let mut atoms = self.bounds.clone();
        atoms.extend(
            facts
                .bounds
                .iter()
                .map(crate::benitoite::bounds::BoundFact::atom),
        );
        add_missing_fact_names(&mut atoms, facts);
        atoms.sort();
        atoms.dedup();
        if atoms.len() > crate::benitoite::bounds::MAX_REMEMBERED_ATOMS {
            return false;
        }
        let mut limits = self.limits.clone();
        for target in &facts.limits {
            limits.absorb(target);
        }
        self.bounds = atoms;
        self.limits = limits;
        self.entry_form = Some(facts.entry_form);
        true
    }
}

fn add_missing_fact_names(bounds: &mut Vec<EffectBound>, facts: &ApprovalFacts) {
    for name in facts
        .effects
        .iter()
        .filter_map(|name| crate::benitoite::Effect::from_name(name))
    {
        // 事実にその名前の範囲が無いときは、全対象として足す。記憶に狭い原子があっても、
        // 事実の名前は全対象を意味するので、狭いままで済ませない。
        if !facts.bounds.iter().any(|bound| bound.name == name) {
            bounds.push(EffectBound {
                name,
                scope: Scope::All,
            });
        }
    }
}

fn facts_limits(facts: &ApprovalFacts) -> LimitMemory {
    let mut limits = LimitMemory::default();
    for target in &facts.limits {
        limits.absorb(target);
    }
    limits
}

/// 報告の範囲を確認の事実にし、記憶に覆われない原子に印を付ける。
///
/// 返す真偽は、今回の原子をすべて記憶（または確認なしの範囲）が覆うかである。
pub fn bound_facts(
    report: &crate::benitoite::report::InspectionReport,
    confirmation: &BTreeSet<crate::benitoite::Effect>,
    remembered: Option<&ConfirmedEffects>,
    automatic: &BTreeSet<crate::benitoite::Effect>,
) -> (Vec<BoundFact>, bool) {
    let mut facts = Vec::new();
    let mut covered = true;
    for effect in confirmation {
        let scopes = report
            .bounds
            .get(effect)
            .cloned()
            .unwrap_or_else(|| vec![Scope::All]);
        for scope in scopes {
            let atom = EffectBound {
                name: *effect,
                scope,
            };
            let known =
                remembered.is_some_and(|memory| memory.covers(&atom)) || automatic.contains(effect);
            if !known {
                covered = false;
            }
            facts.push(BoundFact {
                name: atom.name,
                scope: atom.scope,
                // 記憶がまだ無い最初の確認では、名前の行と同じく印を付けない。
                added: remembered.is_some() && !known,
            });
        }
    }
    facts.sort_by(|a, b| (&a.name, &a.scope).cmp(&(&b.name, &b.scope)));
    facts.dedup();
    (facts, covered)
}

/// 報告の上限を確認の事実にし、記憶より上がった欄に印を付ける。
///
/// 返す真偽は、どの対象の値も記憶より上がっていないかである。
pub fn limit_facts(
    limits: &crate::benitoite::limits::ReportLimits,
    remembered: Option<&ConfirmedEffects>,
) -> (Vec<Limits>, bool) {
    let mut targets = limits.facts();
    let grown = match remembered {
        Some(memory) => limits.grew_from(&memory.limits),
        None => false,
    };
    if let Some(memory) = remembered {
        for target in &mut targets {
            for kind in crate::benitoite::limits::LimitKind::ALL {
                if memory.limits.field_grew(kind, target.field(kind)) {
                    target.field_mut(kind).mark_grown();
                }
            }
        }
    }
    (targets, grown)
}

/// 信頼するループが作る確認の要求と結果。道具の JSON から答えを作らない。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ApprovalRecord {
    pub call_id: String,
    pub kind: ApprovalKind,
    pub facts: ApprovalFacts,
    pub justification: Option<String>,
    pub summary: String,
    pub decision: Option<ApprovalOutcome>,
    pub user_message: Option<String>,
}

/// 確認の受け手だけが作る答えと、拒否に添える利用者の文。
#[derive(Clone, Debug, PartialEq)]
pub struct ApprovalAnswer {
    pub outcome: ApprovalOutcome,
    pub message: Option<String>,
    /// `Effects`・`TestEffects` の許可をセッションの `confirmed_effects` に記憶するか
    /// （設計書 03-03「Confirmation in restricted mode」、05-03「Pre-run confirmation (`session/request_permission`)」）。
    /// TUI の `[y]` と ACP の `allow_always` は真、ACP の `allow_once` は偽とする。
    pub remember_effects: bool,
}

impl ApprovalAnswer {
    /// 通常の答えを作る。`ApprovalOutcome::Approved` は既定でエフェクトをセッションに記憶する。
    pub fn new(outcome: ApprovalOutcome, message: Option<String>) -> Self {
        Self {
            remember_effects: outcome == ApprovalOutcome::Approved,
            outcome,
            message,
        }
    }

    /// その呼び出し 1 回だけを許可し、セッションの `confirmed_effects` を更新しない答えを作る
    /// （設計書 05-03「2. Table of options and remembered scopes by confirmation kind」）。
    pub fn approved_once() -> Self {
        Self {
            outcome: ApprovalOutcome::Approved,
            message: None,
            remember_effects: false,
        }
    }

    /// 通常のコマンドのセッション内許可だけを覚える。再開の記録からは呼ばない。
    pub(crate) fn remember_command(
        &self,
        request: &ApprovalRecord,
        allowed: &mut BTreeSet<String>,
    ) {
        if self.outcome == ApprovalOutcome::ApprovedForSession
            && request.kind == ApprovalKind::Command
            && let Some(command) = &request.facts.command
        {
            allowed.insert(command.clone());
        }
    }
    /// 承認した今回の原子と上限を記憶へ足す。記憶に足せないときは、その呼び出しの
    /// 一回限りの集合を返し、次の呼び出しで確認し直す（設計書 03-03「Confirmation in restricted mode」）。
    pub fn remember_effects(
        &self,
        request: &ApprovalRecord,
        confirmed: &mut BTreeMap<crate::tools::ConfirmKey, ConfirmedEffects>,
    ) -> Option<ConfirmedEffects> {
        if self.outcome == ApprovalOutcome::Approved
            && self.remember_effects
            && let Some(key) = crate::tools::ConfirmKey::from_facts(request.kind, &request.facts)
        {
            let entry = confirmed.entry(key).or_default();
            if !entry.absorb_facts(&request.facts) {
                return Some(ConfirmedEffects::from_facts(&request.facts));
            }
        }
        None
    }
    /// 今回の答えだけからドメインを覚える。再開した記録は許可を復元しない。
    pub(crate) fn remember_domain(&self, request: &ApprovalRecord, domains: &mut BTreeSet<String>) {
        if self.outcome == ApprovalOutcome::ApprovedForSession
            && request.kind == ApprovalKind::WebFetch
            && let Some(domain) = &request.facts.domain
        {
            domains.insert(domain.clone());
        }
    }
}

/// 利用者に代わって確認に答える境界。LLM の道具には公開しない。
pub trait Approver: Send {
    /// この一回の操作への答えを返す。
    fn approve(&mut self, request: &ApprovalRecord) -> ApprovalAnswer;

    /// 利用者に確認の画面を出せるか。非対話の入口では偽。
    fn interactive(&self) -> bool {
        true
    }
}

/// 対話できないときの確認の受け手。操作を許可しない。
#[derive(Debug, Default)]
pub struct NonInteractiveApprover;

impl Approver for NonInteractiveApprover {
    fn approve(&mut self, _request: &ApprovalRecord) -> ApprovalAnswer {
        ApprovalAnswer::new(ApprovalOutcome::Denied, None)
    }

    fn interactive(&self) -> bool {
        false
    }
}

/// 方針が拒否した操作について LLM に返す文。
pub fn policy_denial_message(kind: ApprovalKind) -> &'static str {
    match kind {
        ApprovalKind::CreateProject => text::POLICY_PROJECT_DENIED,
        ApprovalKind::PackageUpdate => text::POLICY_PACKAGE_UPDATE_DENIED,
        ApprovalKind::WriteScope => text::POLICY_WRITE_DENIED,
        ApprovalKind::Command => text::POLICY_COMMAND_DENIED,
        ApprovalKind::Escalate => text::POLICY_ESCALATE_DENIED,
        ApprovalKind::WebFetch | ApprovalKind::Network => text::POLICY_WEB_DENIED,
        ApprovalKind::Effects => text::POLICY_EFFECTS_DENIED,
        ApprovalKind::TestEffects => text::POLICY_TEST_EFFECTS_DENIED,
    }
}

/// 利用者が拒否した操作について LLM に返す文。
pub fn user_denial_message(
    kind: ApprovalKind,
    facts: &ApprovalFacts,
    project: &Path,
    message: Option<&str>,
) -> String {
    let denial = match kind {
        ApprovalKind::CreateProject => text::USER_PROJECT_DENIED.to_owned(),
        ApprovalKind::PackageUpdate => text::USER_PACKAGE_UPDATE_DENIED.to_owned(),
        ApprovalKind::WriteScope => text::USER_WRITE_DENIED.to_owned(),
        ApprovalKind::Command => text::USER_COMMAND_DENIED.to_owned(),
        ApprovalKind::Escalate => text::USER_ESCALATE_DENIED.to_owned(),
        ApprovalKind::WebFetch | ApprovalKind::Network => text::USER_WEB_DENIED.to_owned(),
        ApprovalKind::Effects | ApprovalKind::TestEffects => {
            text::effects_denied(kind, facts, project)
        }
    };
    match message {
        Some(message) => text::with_user_message(&denial, message),
        None => denial,
    }
}

/// 確認の事実から、LLM の説明と独立した要約を作る。
pub fn effects_summary(facts: &ApprovalFacts, project: &Path) -> String {
    text::effects_summary(ApprovalKind::Effects, facts, project)
}

#[cfg(test)]
mod tests;

/// テストのすべての対象を含む確認の要約。
pub fn test_effects_summary(facts: &ApprovalFacts, project: &Path) -> String {
    text::effects_summary(ApprovalKind::TestEffects, facts, project)
}
/// 非対話で許した範囲を超える実行の説明。
pub fn allow_denied(
    kind: ApprovalKind,
    facts: &ApprovalFacts,
    project: &Path,
    allowed: &BTreeSet<crate::benitoite::Effect>,
) -> String {
    text::allow_denied(kind, facts, project, allowed)
}

/// 非対話ではエフェクトの許可と独立に、読まないソースの取り込みを断る。
pub(crate) fn unread_imports_denied(facts: &ApprovalFacts, project: &Path) -> String {
    text::unread_imports_denied(facts, project)
}

/// 新しく作る絶対パスだけから確認の要約を作る。
pub fn create_project_summary(path: &Path) -> String {
    text::create_project_summary(path)
}

/// 更新する依存の別名だけから確認の要約を作る。パッケージの名前などの値は事実の欄に置く。
pub fn package_update_summary(facts: &ApprovalFacts) -> String {
    text::package_update_summary(facts)
}

impl std::iter::FromIterator<crate::benitoite::Effect> for ConfirmedEffects {
    fn from_iter<T: IntoIterator<Item = crate::benitoite::Effect>>(iter: T) -> Self {
        let mut confirmed = Self::default();
        confirmed.add_all_names(&iter.into_iter().collect());
        confirmed
    }
}
