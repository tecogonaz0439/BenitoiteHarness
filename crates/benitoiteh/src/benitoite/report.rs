//! 実行前の報告を全体として検証する（設計書 04-01「Inspection report」）。

use super::bounds::Scope;
use super::limits::{FieldLimit, LimitKind, Limits, ReportLimits};
use super::{Effect, diagnostics::Diagnostic, text};
use serde::{Deserialize, Serialize};
pub(super) mod decode;
use std::collections::{BTreeMap, BTreeSet};

/// 記録にそのまま残すソースのハッシュ。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ContentHash {
    pub algorithm: String,
    pub value: String,
}

/// 確認時に検査した利用者のソース。画面には出さない。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ApprovalSource {
    pub display_path: String,
    pub content_hash: ContentHash,
}

/// 処理系に渡した入口の形。単一ファイルか、プロジェクトのディレクトリか。
///
/// 確認の記憶は形ごとに分ける。ファイルの入口は隣の `package.bnt` を読まず、
/// 依存を使えないため、同じ `main.bnt` でもプロジェクトの入口とは確認の意味が違う
/// （設計書 03-03「Confirmation in restricted mode」、04-01「Starting the language implementation」）。
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryForm {
    /// 一つの `.bnt` ファイルを入口にする。
    #[default]
    SingleFile,
    /// ディレクトリの `main.bnt` と `package.bnt` を入口にする。
    Project,
}

impl EntryForm {
    /// 報告の `entryForm` の綴りを読む。知らない綴りは `None` とする。
    pub fn from_report(value: &str) -> Option<Self> {
        match value {
            "singleFile" => Some(Self::SingleFile),
            "project" => Some(Self::Project),
            _ => None,
        }
    }

    /// 単一ファイルの入口か。記録の既定を省くのに使う。
    pub fn is_single_file(&self) -> bool {
        *self == Self::SingleFile
    }
}

/// 報告ごとのシェル参照の位置を選ぶ。
#[derive(Clone, Copy, Debug)]
pub enum ReportKind {
    Run,
    Test,
}
impl ReportKind {
    fn name(self) -> &'static str {
        match self {
            Self::Run => "checkReport",
            Self::Test => "testCheckReport",
        }
    }
}

/// 実行の確認と方針に使ってよい、確定した報告。
#[derive(Debug)]
pub struct InspectionReport {
    pub effects: BTreeSet<Effect>,
    /// 名前ごとの範囲。報告に `bounds` が無ければ、すべての名前を全対象とする。
    pub bounds: BTreeMap<Effect, Vec<Scope>>,
    pub limits: ReportLimits,
    pub shell_reference: bool,
    pub sources: Vec<ApprovalSource>,
}

/// 検査の誤りと、報告自体を確定できない理由。
#[derive(Debug)]
pub enum ReportError {
    Check(Vec<Diagnostic>),
    Invalid(String),
}

/// 終了状態と一つの完全な JSON を照合し、不完全な集合で実行させない。
pub fn parse(
    bytes: &[u8],
    status: Option<i32>,
    kind: ReportKind,
) -> Result<InspectionReport, ReportError> {
    parse_inner(bytes, status, kind, None)
}

/// 入口の形を指定して報告を照合する。報告の `entryForm` が指定と違えば無効にする。
///
/// 欄の無い報告は、指定した形を使う。`benitoite_test` の報告は Target ごとに
/// 入口の形を持つので、この照合は使わない（設計書 04-01「Inspection report」）。
pub fn parse_with_entry_form(
    bytes: &[u8],
    status: Option<i32>,
    kind: ReportKind,
    expected: EntryForm,
) -> Result<InspectionReport, ReportError> {
    parse_inner(bytes, status, kind, Some(expected))
}

fn parse_inner(
    bytes: &[u8],
    status: Option<i32>,
    kind: ReportKind,
    expected_entry_form: Option<EntryForm>,
) -> Result<InspectionReport, ReportError> {
    let invalid = |reason: &str| ReportError::Invalid(reason.into());
    let header = serde_json::from_slice::<decode::Object<decode::Header>>(bytes)
        .map_err(|_| invalid(text::REPORT_JSON))?
        .0
        .ok_or_else(|| invalid(text::REPORT_JSON))?;
    if header.schema.unsigned() != Some(1) {
        return Err(invalid(text::REPORT_SCHEMA));
    }
    if header.kind.string() != Some(kind.name()) {
        return Err(invalid(text::REPORT_KIND));
    }
    match header.status.string() {
        Some("checkError") => {
            let check = serde_json::from_slice::<decode::Object<decode::Check>>(bytes)
                .map_err(|_| invalid(text::REPORT_DIAGNOSTICS))?
                .0;
            return Err(ReportError::Check(
                check
                    .and_then(|c| c.diagnostics)
                    .ok_or_else(|| invalid(text::REPORT_DIAGNOSTICS))?,
            ));
        }
        Some("usageError") => {
            let usage = serde_json::from_slice::<decode::Object<decode::Usage>>(bytes)
                .map_err(|_| invalid(text::REPORT_DIAGNOSTICS))?
                .0;
            let message = usage
                .and_then(|u| u.diagnostics.0)
                .and_then(|d| d.first)
                .ok_or_else(|| invalid(text::REPORT_DIAGNOSTICS))?;
            return Err(invalid(&super::diagnostics::one_line(&message)));
        }
        Some("ok") => {}
        _ => return Err(invalid(text::REPORT_STATUS)),
    }
    if status != Some(0) {
        return Err(invalid(&text::skill_exit(status)));
    }
    let success = serde_json::from_slice::<decode::Object<decode::Success>>(bytes)
        .map_err(|_| invalid(text::REPORT_JSON))?
        .0
        .ok_or_else(|| invalid(text::REPORT_JSON))?;
    if success.complete.boolean() != Some(true) {
        return Err(invalid(text::REPORT_INCOMPLETE));
    }
    if success.executed.boolean() != Some(false) {
        return Err(invalid(text::REPORT_EXECUTED));
    }
    let aggregate = success
        .aggregate
        .0
        .ok_or_else(|| invalid(text::REPORT_AGGREGATE))?;
    if aggregate.basis.string() != Some("declaredUpperBound") {
        return Err(invalid(text::REPORT_BASIS));
    }
    let effects = aggregate
        .expanded
        .0
        .ok_or_else(|| invalid(text::REPORT_EFFECTS))?;
    if effects.invalid {
        return Err(invalid(text::REPORT_EFFECTS));
    }
    let limits = read_limits(kind, &success.limits, success.targets.0.as_ref()).map_err(invalid)?;
    let targets = success
        .targets
        .0
        .ok_or_else(|| invalid(text::REPORT_TARGETS))?;
    // 入口の形の欄は、照合するときだけ判定する。照合しない `benitoite_test` の報告は、
    // 照合しないときは、欄の無い・知らない綴り・型の違う値を読み飛ばす。
    if let Some(expected) = expected_entry_form {
        for form in &targets.entry_forms {
            match form {
                decode::FormField::Absent => {}
                decode::FormField::Known(form) if *form == expected => {}
                decode::FormField::Known(_) | decode::FormField::Invalid => {
                    return Err(invalid(text::REPORT_ENTRY_FORM));
                }
            }
        }
    }
    let sources = success
        .sources
        .0
        .ok_or_else(|| invalid(text::REPORT_SOURCES))?;
    if sources.invalid {
        return Err(invalid(text::REPORT_SOURCES));
    }
    let bounds = match aggregate.bounds.0 {
        Some(bounds) if bounds.overflow => all_bounds(&effects.values),
        Some(bounds) if bounds.malformed => return Err(invalid(text::REPORT_EFFECTS)),
        Some(bounds) => read_bounds(bounds.atoms, &effects.values).map_err(invalid)?,
        None => all_bounds(&effects.values),
    };
    Ok(InspectionReport {
        effects: effects.values,
        bounds,
        limits,
        shell_reference: match kind {
            ReportKind::Run => targets.run,
            ReportKind::Test => targets.test,
        },
        sources: sources.values,
    })
}

fn read_limits(
    kind: ReportKind,
    top: &decode::Presence<decode::LimitsValue>,
    targets: Option<&decode::Targets>,
) -> Result<ReportLimits, &'static str> {
    let top_value = decode_presence(top);
    let empty = Vec::new();
    let target_presences = targets.map_or(&empty, |targets| &targets.limits);
    let target_values: Vec<_> = target_presences.iter().map(decode_presence).collect();
    match kind {
        ReportKind::Run => {
            let any_target = target_values.iter().any(Option::is_some);
            if !top.1 && any_target {
                return Err(text::REPORT_LIMITS);
            }
            if !top.1 {
                return Ok(ReportLimits::default());
            }
            let top_value = top_value.ok_or(text::REPORT_LIMITS)?;
            if !target_presences.is_empty() {
                for value in &target_values {
                    let value = value.as_ref().ok_or(text::REPORT_LIMITS)?;
                    if *value != top_value {
                        return Err(text::REPORT_LIMITS);
                    }
                }
            }
            Ok(ReportLimits {
                overall: Some(top_value),
                targets: target_values
                    .into_iter()
                    .map(Option::unwrap_or_default)
                    .collect(),
                present: true,
            })
        }
        ReportKind::Test => Ok(ReportLimits {
            overall: None,
            present: target_values.iter().any(Option::is_some),
            targets: target_values
                .into_iter()
                .map(Option::unwrap_or_default)
                .collect(),
        }),
    }
}

fn decode_presence(value: &decode::Presence<decode::LimitsValue>) -> Option<Limits> {
    if !value.1 {
        return None;
    }
    match &value.0 {
        Some(value) => Some(decode_limits(value)),
        None => Some(unknown_limits()),
    }
}

fn unknown_limits() -> Limits {
    let mut limits = Limits::default();
    for kind in LimitKind::ALL {
        *limits.field_mut(kind) = FieldLimit::Unknown { grown: false };
    }
    limits.unreported = true;
    limits
}

fn decode_limits(value: &decode::LimitsValue) -> Limits {
    let mut limits = Limits::default();
    *limits.field_mut(LimitKind::MaxCallStack) =
        decode_field(LimitKind::MaxCallStack, &value.max_call_stack);
    *limits.field_mut(LimitKind::WasmMemory) =
        decode_field(LimitKind::WasmMemory, &value.wasm_memory);
    *limits.field_mut(LimitKind::WasmFuel) = decode_field(LimitKind::WasmFuel, &value.wasm_fuel);
    *limits.field_mut(LimitKind::WasmTransfer) =
        decode_field(LimitKind::WasmTransfer, &value.wasm_transfer);
    limits
}

fn decode_field(kind: LimitKind, value: &decode::Presence<decode::LimitValue>) -> FieldLimit {
    if !value.1 {
        return FieldLimit::Missing;
    }
    let Some(value) = &value.0 else {
        return FieldLimit::Unknown { grown: false };
    };
    let Some(source) = value.source.string() else {
        return FieldLimit::Unknown { grown: false };
    };
    if kind == LimitKind::WasmFuel {
        let Some(fuel) = value.value.unsigned() else {
            return FieldLimit::Unknown { grown: false };
        };
        return FieldLimit::Value {
            value: fuel.to_string(),
            bytes: None,
            fuel: Some(fuel),
            source: source.into(),
            grown: false,
        };
    }
    let (Some(bytes), Some(spelling)) = (value.bytes.unsigned(), value.value.string()) else {
        return FieldLimit::Unknown { grown: false };
    };
    FieldLimit::Value {
        value: spelling.into(),
        bytes: Some(bytes),
        fuel: None,
        source: source.into(),
        grown: false,
    }
}

fn all_bounds(expanded: &BTreeSet<Effect>) -> BTreeMap<Effect, Vec<Scope>> {
    expanded
        .iter()
        .filter(|effect| **effect != Effect::AssertCheck)
        .map(|effect| (*effect, vec![Scope::All]))
        .collect()
}

fn read_bounds(
    atoms: Vec<(decode::Scalar, Scope)>,
    expanded: &BTreeSet<Effect>,
) -> Result<BTreeMap<Effect, Vec<Scope>>, &'static str> {
    let mut bounds: BTreeMap<Effect, Vec<Scope>> = BTreeMap::new();
    for (name, scope) in atoms {
        let name = name.string().ok_or(text::REPORT_EFFECTS)?;
        let effect = Effect::from_name(name).ok_or(text::REPORT_EFFECTS)?;
        // 表明は確認の対象ではないので、範囲の判定にも記憶にも使わない。
        if effect == Effect::AssertCheck {
            continue;
        }
        if !expanded.contains(&effect) {
            return Err(text::REPORT_EFFECTS);
        }
        bounds
            .entry(effect)
            .or_default()
            .push(restrict_scope(effect, scope));
    }
    for effect in expanded {
        if *effect == Effect::AssertCheck {
            continue;
        }
        bounds.entry(*effect).or_insert_with(|| vec![Scope::All]);
    }
    for scopes in bounds.values_mut() {
        scopes.sort();
        scopes.dedup();
    }
    Ok(bounds)
}

fn restrict_scope(effect: Effect, scope: Scope) -> Scope {
    match effect {
        Effect::FileRead | Effect::FileWrite => match scope {
            Scope::All | Scope::PathExact { .. } | Scope::PathTree { .. } => scope,
            Scope::Endpoint { .. } => Scope::All,
        },
        Effect::HttpConnect => match scope {
            Scope::All | Scope::Endpoint { .. } => scope,
            Scope::PathExact { .. } | Scope::PathTree { .. } => Scope::All,
        },
        Effect::State
        | Effect::Log
        | Effect::ConsoleRead
        | Effect::ConsoleWrite
        | Effect::ProcessRun
        | Effect::ProcessExit
        | Effect::ProcessEnvironment
        | Effect::ClockTime
        | Effect::RandomGenerate
        | Effect::HttpListen
        | Effect::AssertCheck => Scope::All,
    }
}
