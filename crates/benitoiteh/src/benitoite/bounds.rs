//! 検査の報告の範囲（`bounds`）を読み、記憶した範囲による被覆を判定する
//! （設計書 04-01「Inspection report」、03-03「Confirmation in restricted mode」）。
//!
//! 処理系は範囲を字句で比べる。ここでも同じく字句だけで比べ、ファイルシステムの
//! 状態や名前の解決に頼らない。読めない範囲は、範囲を取らない全対象へ倒す。

use serde::{Deserialize, Serialize};
use std::net::IpAddr;

/// 一つの報告で読む原子の数の上限。超えたら報告の範囲を名前ごとの全対象へ畳む。
pub const MAX_REPORT_ATOMS: usize = 1_000;
/// 記憶に置く原子の数の上限。超える確認は記憶へ足さず、その一回限りの集合にする。
pub const MAX_REMEMBERED_ATOMS: usize = 1_000;

/// エフェクトの名前と、その範囲の原子。
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct EffectBound {
    pub name: super::Effect,
    pub scope: Scope,
}

/// 確認の事実に残す原子。記憶に覆われない原子には印を付ける。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BoundFact {
    pub name: super::Effect,
    pub scope: Scope,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub added: bool,
}

impl BoundFact {
    /// 記憶と比べるための原子。
    pub fn atom(&self) -> EffectBound {
        EffectBound {
            name: self.name,
            scope: self.scope.clone(),
        }
    }
}

/// 処理系の報告の `scope`。知らない形と壊れた値は `All` にする。
#[derive(Clone, Debug, Default, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum Scope {
    /// 範囲を取らない。名前のすべての対象を覆う。
    #[default]
    #[serde(rename = "all")]
    All,
    /// 一つのパスだけ。
    #[serde(rename = "pathExact")]
    PathExact { path: String },
    /// パスとその下。木そのものを含む。
    #[serde(rename = "pathTree")]
    PathTree { path: String },
    /// ホストとポートの閉区間。
    #[serde(rename = "endpoint")]
    Endpoint { host: Host, ports: Ports },
}

impl Scope {
    /// 一つの原子が、同じ名前のもう一つの原子を覆うか。
    ///
    /// 和では判定しない。どの原子も自分自身の構造を覆う（反射的）ことを、
    /// 確認の直後の再検査が前提にしている。
    pub fn covers(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::All, _) => true,
            // 今回の全対象を覆うのは、記憶した全対象だけである。
            (_, Self::All) => false,
            (Self::PathExact { path: a }, Self::PathExact { path: b }) => a == b,
            (Self::PathTree { path: a }, Self::PathExact { path: b })
            | (Self::PathTree { path: a }, Self::PathTree { path: b }) => {
                let (Some(a), Some(b)) = (path_components(a), path_components(b)) else {
                    return false;
                };
                b.starts_with(&a)
            }
            (
                Self::Endpoint { host, ports },
                Self::Endpoint {
                    host: other_host,
                    ports: other_ports,
                },
            ) => host.covers(other_host) && ports.covers(other_ports),
            _ => false,
        }
    }
}

/// パスを `/` で分ける。検証と同じ規則で、`.`・`..`・空の要素を残したまま返す。
///
/// `Path::components` は `.` と重なった `/` を黙って消すので使わない。
pub fn path_components(path: &str) -> Option<Vec<&str>> {
    let rest = path.strip_prefix('/')?;
    if path.contains('\0') || path.contains('\\') {
        return None;
    }
    if rest.is_empty() {
        return Some(Vec::new());
    }
    if rest.ends_with('/') {
        return None;
    }
    let components: Vec<_> = rest.split('/').collect();
    if components
        .iter()
        .any(|part| part.is_empty() || *part == "." || *part == "..")
    {
        return None;
    }
    Some(components)
}

/// 報告から読んだパスを、被覆の判定に使える形にする。
pub fn path_scope(kind: PathKind, path: &str) -> Scope {
    if path_components(path).is_none() {
        Scope::All
    } else {
        match kind {
            PathKind::Exact => Scope::PathExact {
                path: path.to_owned(),
            },
            PathKind::Tree => Scope::PathTree {
                path: path.to_owned(),
            },
        }
    }
}

/// 報告のパスの種類。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PathKind {
    Exact,
    Tree,
}

/// ポートの閉区間。
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct Ports {
    pub minimum: u16,
    pub maximum: u16,
}

impl Ports {
    /// 読めたポートの区間。壊れた値は `None` にして全対象へ倒す。
    pub fn new(minimum: u64, maximum: u64) -> Option<Self> {
        if minimum > maximum || maximum > u64::from(u16::MAX) {
            return None;
        }
        Some(Self {
            minimum: u16::try_from(minimum).ok()?,
            maximum: u16::try_from(maximum).ok()?,
        })
    }

    fn covers(&self, other: &Self) -> bool {
        self.minimum <= other.minimum && other.maximum <= self.maximum
    }

    /// 画面に示す形。単一のポートは区間にしない。
    pub fn display(&self) -> String {
        if self.minimum == self.maximum {
            self.minimum.to_string()
        } else {
            format!("{}-{}", self.minimum, self.maximum)
        }
    }
}

/// ホストの範囲。名前と IP は互いに覆わない。
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Host {
    Name(HostName),
    Ip(HostIp),
}

impl Host {
    fn covers(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Name(a), Self::Name(b)) => a.covers(b),
            (Self::Ip(a), Self::Ip(b)) => a.covers(b),
            _ => false,
        }
    }
}

/// 名前のホストの範囲。
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct HostName {
    pub kind: HostNameKind,
    pub name: String,
}

impl HostName {
    fn covers(&self, other: &Self) -> bool {
        match self.kind {
            HostNameKind::Exact => other.kind == HostNameKind::Exact && self.name == other.name,
            HostNameKind::One => match other.kind {
                // 一つ下のラベルだけを覆う。ラベルの境界で比べる。
                HostNameKind::Exact => one_label_below(&other.name, &self.name),
                HostNameKind::One => self.name == other.name,
                HostNameKind::Many => false,
            },
            HostNameKind::Many => match other.kind {
                // 幹そのものは含まず、一段以上下を覆う。同じ many は反射的に覆う。
                HostNameKind::Exact => below(&other.name, &self.name),
                HostNameKind::One | HostNameKind::Many => {
                    self.name == other.name || below(&other.name, &self.name)
                }
            },
        }
    }
}

/// `name` が `base` のちょうど一つのラベルの下にあるか。
fn one_label_below(name: &str, base: &str) -> bool {
    let Some(prefix) = name.strip_suffix(base).and_then(|p| p.strip_suffix('.')) else {
        return false;
    };
    !prefix.is_empty() && !prefix.contains('.')
}

/// `name` が `base` の下（一段以上）にあるか。
fn below(name: &str, base: &str) -> bool {
    let Some(prefix) = name.strip_suffix(base).and_then(|p| p.strip_suffix('.')) else {
        return false;
    };
    !prefix.is_empty()
}

/// 報告のホストの種類。
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HostNameKind {
    Exact,
    One,
    Many,
}

/// IP のホストの範囲。
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostIp {
    pub kind: HostIpKind,
    pub family: Family,
    /// 処理系が返した正規形の綴り。比べるときに読み直す。
    pub address: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix_length: Option<u8>,
}

impl HostIp {
    fn covers(&self, other: &Self) -> bool {
        if self.family != other.family {
            return false;
        }
        let (Some(address), Some(other_address)) = (self.parsed(), other.parsed()) else {
            return false;
        };
        if family_of(address) != self.family || family_of(other_address) != other.family {
            return false;
        }
        match (self.kind, other.kind) {
            (HostIpKind::Exact, HostIpKind::Exact) => address == other_address,
            (HostIpKind::Cidr, HostIpKind::Exact) => self.prefix_matches(address, other_address),
            (HostIpKind::Cidr, HostIpKind::Cidr) => {
                let (Some(prefix), Some(other_prefix)) = (self.prefix_length, other.prefix_length)
                else {
                    return false;
                };
                other_prefix >= prefix && self.prefix_matches(address, other_address)
            }
            (HostIpKind::Exact, HostIpKind::Cidr) => false,
        }
    }

    fn parsed(&self) -> Option<IpAddr> {
        self.address.parse().ok()
    }

    fn prefix_matches(&self, address: IpAddr, other: IpAddr) -> bool {
        let Some(prefix) = self.prefix_length else {
            return false;
        };
        let (Some(a), Some(b), Some(bits)) = (bits(address), bits(other), family_bits(self.family))
        else {
            return false;
        };
        let prefix = u32::from(prefix);
        if prefix > bits {
            return false;
        }
        if prefix == 0 {
            return true;
        }
        let shift = bits.saturating_sub(prefix);
        match (a.checked_shr(shift), b.checked_shr(shift)) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        }
    }
}

/// IP の族。v4 と、v4 を写した v6 を別のものとして扱う。
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    V4,
    V6,
}

/// 報告の IP の種類。
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HostIpKind {
    Exact,
    Cidr,
}

fn family_of(address: IpAddr) -> Family {
    match address {
        IpAddr::V4(_) => Family::V4,
        IpAddr::V6(_) => Family::V6,
    }
}

fn family_bits(family: Family) -> Option<u32> {
    match family {
        Family::V4 => Some(32),
        Family::V6 => Some(128),
    }
}

/// IP を族に応じたビット列にする。`to_canonical` と `to_ipv4_mapped` は使わない。
fn bits(address: IpAddr) -> Option<u128> {
    match address {
        IpAddr::V4(address) => Some(u128::from(u32::from_be_bytes(address.octets()))),
        IpAddr::V6(address) => Some(u128::from_be_bytes(address.octets())),
    }
}

/// 報告の `address` と `family` を読む。族の食い違いは `None` にして全対象へ倒す。
pub fn ip_host(
    kind: HostIpKind,
    family: Family,
    address: &str,
    prefix: Option<u64>,
) -> Option<Host> {
    let address = address.parse::<IpAddr>().ok()?;
    if family_of(address) != family {
        return None;
    }
    let host = match kind {
        HostIpKind::Exact => HostIp {
            kind,
            family,
            address: address.to_string(),
            prefix_length: None,
        },
        HostIpKind::Cidr => {
            let prefix = prefix?;
            let bits = family_bits(family)?;
            if prefix > u64::from(bits) {
                return None;
            }
            HostIp {
                kind,
                family,
                address: address.to_string(),
                prefix_length: Some(u8::try_from(prefix).ok()?),
            }
        }
    };
    Some(Host::Ip(host))
}

/// 報告の名前のホストを読む。空の名前やホストに現れない文字は `None` にする。
pub fn name_host(kind: HostNameKind, name: &str) -> Option<Host> {
    if name.is_empty()
        || name
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace() || matches!(ch, '/' | ':' | '\\' | '*'))
    {
        return None;
    }
    Some(Host::Name(HostName {
        kind,
        name: name.to_owned(),
    }))
}

/// 画面に示す範囲。パスとホストは信頼しない文字列なので、示す側で `sanitize_fact_text` を通す。
pub fn display(scope: &Scope) -> String {
    match scope {
        Scope::All => "all targets".into(),
        Scope::PathExact { path } => path.clone(),
        Scope::PathTree { path } => {
            if path == "/" {
                "/**".into()
            } else {
                format!("{path}/**")
            }
        }
        Scope::Endpoint { host, ports } => format!("{}:{}", display_host(host), ports.display()),
    }
}

fn display_host(host: &Host) -> String {
    match host {
        Host::Name(host) => match host.kind {
            HostNameKind::Exact => host.name.clone(),
            HostNameKind::One => format!("*.{}", host.name),
            HostNameKind::Many => format!("**.{}", host.name),
        },
        Host::Ip(host) => match host.kind {
            HostIpKind::Exact => match host.address.parse::<IpAddr>() {
                Ok(IpAddr::V6(_)) => format!("[{}]", host.address),
                _ => host.address.clone(),
            },
            HostIpKind::Cidr => match host.prefix_length {
                Some(prefix) => format!("{}/{}", host.address, prefix),
                None => host.address.clone(),
            },
        },
    }
}

#[cfg(test)]
mod tests;
