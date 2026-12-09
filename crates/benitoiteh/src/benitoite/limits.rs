//! 検査の報告の実行の上限（`limits`）を読み、記憶した値との上下を比べる
//! （設計書 04-01「Inspection report」、03-03「Confirmation in restricted mode」）。
//!
//! 報告の値は `bytes`（`wasmFuel` は `value`）で比べる。読めない値は「不明」とし、
//! 記憶にも一回限りの集合にも入れない。不明は「上がった」として確認し直す側へ倒す。

use serde::{Deserialize, Serialize};

/// 四つの上限の欄。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LimitKind {
    MaxCallStack,
    WasmMemory,
    WasmFuel,
    WasmTransfer,
}

impl LimitKind {
    pub const ALL: [Self; 4] = [
        Self::MaxCallStack,
        Self::WasmMemory,
        Self::WasmFuel,
        Self::WasmTransfer,
    ];

    /// `package.bnt` のキーと画面に合わせた名前。
    pub const fn label(self) -> &'static str {
        match self {
            Self::MaxCallStack => "max-call-stack",
            Self::WasmMemory => "wasm-memory",
            Self::WasmFuel => "wasm-fuel",
            Self::WasmTransfer => "wasm-transfer",
        }
    }

    /// 処理系の既定の綴り。
    pub const fn default_value(self) -> &'static str {
        match self {
            Self::MaxCallStack => "1GiB",
            Self::WasmMemory => "64MiB",
            Self::WasmFuel => "10000000000",
            Self::WasmTransfer => "256MiB",
        }
    }

    /// 大きさの欄か（`wasmFuel` だけが数える量）。
    pub const fn is_size(self) -> bool {
        !matches!(self, Self::WasmFuel)
    }
}

/// 報告が示した一つの対象の上限。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Limits {
    #[serde(default, skip_serializing_if = "FieldLimit::is_missing")]
    pub max_call_stack: FieldLimit,
    #[serde(default, skip_serializing_if = "FieldLimit::is_missing")]
    pub wasm_memory: FieldLimit,
    #[serde(default, skip_serializing_if = "FieldLimit::is_missing")]
    pub wasm_fuel: FieldLimit,
    #[serde(default, skip_serializing_if = "FieldLimit::is_missing")]
    pub wasm_transfer: FieldLimit,
    /// 報告の `limits` が `null` で、上限を報告しなかった。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unreported: bool,
}

impl Limits {
    /// 欄を取り出す。
    pub fn field(&self, kind: LimitKind) -> &FieldLimit {
        match kind {
            LimitKind::MaxCallStack => &self.max_call_stack,
            LimitKind::WasmMemory => &self.wasm_memory,
            LimitKind::WasmFuel => &self.wasm_fuel,
            LimitKind::WasmTransfer => &self.wasm_transfer,
        }
    }

    /// 欄を書き換える。
    pub fn field_mut(&mut self, kind: LimitKind) -> &mut FieldLimit {
        match kind {
            LimitKind::MaxCallStack => &mut self.max_call_stack,
            LimitKind::WasmMemory => &mut self.wasm_memory,
            LimitKind::WasmFuel => &mut self.wasm_fuel,
            LimitKind::WasmTransfer => &mut self.wasm_transfer,
        }
    }

    /// どの欄も報告されていない。
    pub fn is_missing(&self) -> bool {
        !self.unreported
            && LimitKind::ALL
                .into_iter()
                .all(|kind| self.field(kind).is_missing())
    }

    /// `null` または読めない値がある。確認しても実行を断る。
    pub fn has_unknown(&self) -> bool {
        self.unreported
            || LimitKind::ALL
                .into_iter()
                .any(|kind| self.field(kind).is_unknown())
    }

    /// 値の分だけを、一回限りの集合と記憶に使う形へ写す。
    pub fn values(&self) -> LimitMemory {
        let mut memory = LimitMemory::default();
        memory.absorb(self);
        memory
    }
}

/// 一つの欄の状態。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum FieldLimit {
    /// 報告の対象に欄が無い（古い処理系）。
    #[default]
    Missing,
    /// 報告に欄が無く、記憶した値より上がった（確認の事実の表示だけに使う）。
    MissingGrown,
    /// `null` か、型の違う値。
    Unknown {
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        grown: bool,
    },
    /// 読めた値。
    Value {
        /// `package.bnt` に書かれた綴り。
        value: String,
        /// 大きさの欄のバイト数。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bytes: Option<u64>,
        /// `wasmFuel` の数。
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fuel: Option<u64>,
        /// `entryPackage`・`commandLine`・`default` など。
        source: String,
        /// 記憶より上がった印。
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        grown: bool,
    },
}

impl FieldLimit {
    /// 欄が無い。
    pub fn is_missing(&self) -> bool {
        matches!(self, Self::Missing)
    }

    /// 読めなかった。
    pub fn is_unknown(&self) -> bool {
        matches!(self, Self::Unknown { .. })
    }

    /// 比べるための数。読めない値は `None`。
    pub fn measure(&self) -> Option<u64> {
        match self {
            Self::Value { bytes, fuel, .. } => bytes.or(*fuel),
            Self::Missing | Self::MissingGrown | Self::Unknown { .. } => None,
        }
    }

    /// 記憶より上がったかを記録する。欄そのものが無いときは、画面に理由を出す形へ変える。
    pub fn mark_grown(&mut self) {
        match self {
            Self::Unknown { grown } | Self::Value { grown, .. } => *grown = true,
            Self::Missing => *self = Self::MissingGrown,
            Self::MissingGrown => {}
        }
    }

    /// 画面に示すか。出どころが既定でない欄、読めなかった欄、上がった印の付いた欄を示す。
    pub fn is_shown(&self) -> bool {
        match self {
            Self::Value { source, grown, .. } => source != "default" || *grown,
            Self::Unknown { .. } | Self::MissingGrown => true,
            Self::Missing => false,
        }
    }

    /// 画面に示す一行。
    pub fn describe(&self, kind: LimitKind) -> String {
        let mark = if self.is_grown() { "+ " } else { "" };
        match self {
            Self::Value { value, source, .. } if source == "default" => {
                format!("{mark}{} {value} (default)", kind.label())
            }
            Self::Value { value, source, .. } => format!(
                "{mark}{} {value} ({}; default {})",
                kind.label(),
                display_source(source),
                kind.default_value()
            ),
            Self::Unknown { .. } => format!(
                "{mark}{} unknown (default {})",
                kind.label(),
                kind.default_value()
            ),
            Self::MissingGrown => format!(
                "{mark}{}: the report has no limit field (default {})",
                kind.label(),
                kind.default_value()
            ),
            Self::Missing => String::new(),
        }
    }

    fn is_grown(&self) -> bool {
        match self {
            Self::Unknown { grown } | Self::Value { grown, .. } => *grown,
            Self::MissingGrown => true,
            Self::Missing => false,
        }
    }
}

fn display_source(source: &str) -> &str {
    match source {
        "entryPackage" => "package.bnt",
        "" => "unknown",
        other => other,
    }
}

/// 記憶した上限。欄ごとの最大値だけを持ち、不明の値は入れない。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LimitMemory {
    pub max_call_stack: Option<u64>,
    pub wasm_memory: Option<u64>,
    pub wasm_fuel: Option<u64>,
    pub wasm_transfer: Option<u64>,
}

impl LimitMemory {
    /// 欄の記憶の値を取り出す。
    pub fn field(&self, kind: LimitKind) -> Option<u64> {
        match kind {
            LimitKind::MaxCallStack => self.max_call_stack,
            LimitKind::WasmMemory => self.wasm_memory,
            LimitKind::WasmFuel => self.wasm_fuel,
            LimitKind::WasmTransfer => self.wasm_transfer,
        }
    }

    fn field_mut(&mut self, kind: LimitKind) -> &mut Option<u64> {
        match kind {
            LimitKind::MaxCallStack => &mut self.max_call_stack,
            LimitKind::WasmMemory => &mut self.wasm_memory,
            LimitKind::WasmFuel => &mut self.wasm_fuel,
            LimitKind::WasmTransfer => &mut self.wasm_transfer,
        }
    }

    /// 読めた値だけを、欄ごとの最大値として足す。
    pub fn absorb(&mut self, limits: &Limits) {
        for kind in LimitKind::ALL {
            let Some(value) = limits.field(kind).measure() else {
                continue;
            };
            let slot = self.field_mut(kind);
            *slot = Some(slot.map_or(value, |current| current.max(value)));
        }
    }

    /// 別の記憶の値を、欄ごとの最大値として足す。
    pub fn merge(&mut self, other: &Self) {
        for kind in LimitKind::ALL {
            let Some(value) = other.field(kind) else {
                continue;
            };
            let slot = self.field_mut(kind);
            *slot = Some(slot.map_or(value, |current| current.max(value)));
        }
    }

    /// 今回の値が記憶より上か。不明と、読めない欄は上とみなす。
    pub fn grew_from(&self, limits: &Limits) -> bool {
        LimitKind::ALL
            .into_iter()
            .any(|kind| field_grew(self.field(kind), limits.field(kind)))
    }

    /// 一つの欄が記憶より上か。画面の `+` と判定に同じ規則を使う。
    pub fn field_grew(&self, kind: LimitKind, current: &FieldLimit) -> bool {
        field_grew(self.field(kind), current)
    }
}

fn field_grew(remembered: Option<u64>, current: &FieldLimit) -> bool {
    match current {
        // 記憶に値が無いときの既定は、処理系の既定を基準にする。既定の値そのものは
        // 上がったとしない。既定でない値（package.bnt・コマンドライン）は上がったとする。
        FieldLimit::Missing | FieldLimit::MissingGrown => remembered.is_some(),
        FieldLimit::Unknown { .. } => true,
        FieldLimit::Value { source, .. } => match (current.measure(), remembered) {
            (Some(value), Some(remembered)) => value > remembered,
            (Some(_), None) => source != "default",
            (None, _) => true,
        },
    }
}

/// 報告の対象ごとに読んだ上限の集まり。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ReportLimits {
    /// run の最上位の `limits`。test では使わない。
    pub overall: Option<Limits>,
    /// 対象ごとの `limits`。
    pub targets: Vec<Limits>,
    /// 報告に `limits` の欄があったか。無ければ古い処理系として何も示さない。
    pub present: bool,
}

impl ReportLimits {
    /// 比べる対象の上限。対象が無ければ最上位を使う。
    fn compared(&self) -> Vec<&Limits> {
        if self.targets.is_empty() {
            self.overall.iter().collect()
        } else {
            self.targets.iter().collect()
        }
    }

    /// どの対象かの値も、記憶より上か。
    pub fn grew_from(&self, memory: &LimitMemory) -> bool {
        if !self.present {
            // 欄の無い報告は、記憶した値を確かめられないので上とみなす。
            return LimitKind::ALL
                .into_iter()
                .any(|kind| memory.field(kind).is_some());
        }
        self.compared()
            .into_iter()
            .any(|limits| memory.grew_from(limits))
    }

    /// 読めない値があるか。
    pub fn has_unknown(&self) -> bool {
        self.present && self.compared().into_iter().any(Limits::has_unknown)
    }

    /// 既定でない値の欄があるか。確認なしの一時スクリプトの経路を止めるのに使う。
    pub fn has_non_default(&self) -> bool {
        self.present
            && self.compared().into_iter().any(|limits| {
                LimitKind::ALL.into_iter().any(|kind| {
                    matches!(
                        limits.field(kind),
                        FieldLimit::Value { source, .. } if source != "default"
                    )
                })
            })
    }

    /// 確認の事実に残す、対象ごとの上限。
    pub fn facts(&self) -> Vec<Limits> {
        if !self.present {
            return Vec::new();
        }
        if self.targets.is_empty() {
            self.overall.iter().cloned().collect()
        } else {
            self.targets.clone()
        }
    }
}

/// 道具の結果の本文に足す一行。既定と違う欄が無ければ `None`。
///
/// テストでは同じ（欄、値、出どころ）の組を一度だけ示し、その組を持つ対象の件数と、
/// 道具が解決した対象のパスを添える（設計書 01-03「benitoite_test (restricted mode)」）。
pub fn tool_result_line(
    limits: &ReportLimits,
    paths: &[std::path::PathBuf],
    test: bool,
) -> Option<String> {
    if !limits.present {
        return None;
    }
    let targets: Vec<&Limits> = if limits.targets.is_empty() {
        limits.overall.iter().collect()
    } else {
        limits.targets.iter().collect()
    };
    let total = targets.len();
    let mut groups: Vec<(LimitKind, String, usize)> = Vec::new();
    let mut unreported = false;
    for target in &targets {
        if target.unreported {
            unreported = true;
            continue;
        }
        for kind in LimitKind::ALL {
            let field = target.field(kind);
            if !field.is_shown() {
                continue;
            }
            let described = field.describe(kind);
            let description = described
                .strip_prefix("+ ")
                .unwrap_or(&described)
                .to_owned();
            match groups
                .iter_mut()
                .find(|(group_kind, group, _)| *group_kind == kind && *group == description)
            {
                Some((_, _, count)) => *count = count.saturating_add(1),
                None => groups.push((kind, description, 1)),
            }
        }
    }
    let mut parts: Vec<String> = Vec::new();
    if unreported {
        parts.push("the processor did not report execution limits".into());
    }
    for (_, description, count) in groups {
        if test {
            let noun = if total == 1 { "target" } else { "targets" };
            parts.push(format!("{description} ({count} of {total} {noun})"));
        } else {
            parts.push(description);
        }
    }
    if parts.is_empty() {
        return None;
    }
    let mut line = format!("Limits: {}", parts.join(", "));
    if test && !paths.is_empty() {
        let paths = paths
            .iter()
            .map(|path| crate::benitoite::display::one_line(&path.to_string_lossy()))
            .collect::<Vec<_>>()
            .join(", ");
        line.push_str(&format!("; targets: {paths}"));
    }
    Some(line)
}

#[cfg(test)]
mod tests;

/// 確認の画面に示す上限の行。テストでは同じ組を一度だけ示し、対象の件数を添える。
pub fn fact_lines(targets: &[Limits], test: bool) -> Vec<String> {
    let total = targets.len();
    let mut groups: Vec<(String, bool, usize)> = Vec::new();
    let mut unreported = false;
    for target in targets {
        if target.unreported {
            unreported = true;
            continue;
        }
        for kind in LimitKind::ALL {
            let field = target.field(kind);
            if !field.is_shown() {
                continue;
            }
            let described = field.describe(kind);
            let grown = described.starts_with("+ ");
            let plain = described
                .strip_prefix("+ ")
                .unwrap_or(&described)
                .to_owned();
            match groups.iter_mut().find(|(group, _, _)| *group == plain) {
                Some((_, group_grown, count)) => {
                    *group_grown |= grown;
                    *count = count.saturating_add(1);
                }
                None => groups.push((plain, grown, 1)),
            }
        }
    }
    let mut lines = Vec::new();
    if unreported {
        lines.push("The processor did not report execution limits.".into());
    }
    for (plain, grown, count) in groups {
        let mark = if grown { "+ " } else { "" };
        if test {
            let noun = if total == 1 { "target" } else { "targets" };
            lines.push(format!("{mark}{plain} ({count} of {total} {noun})"));
        } else {
            lines.push(format!("{mark}{plain}"));
        }
    }
    lines
}
