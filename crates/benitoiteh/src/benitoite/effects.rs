//! 処理系の原子エフェクトを確認と OS の方針へ変換する（設計書 04-01、03-02）。

use crate::sandbox::{ReadAccess, RestrictedAccess, RestrictedNetwork};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;

/// `--allow-effects` と検査の報告が共有する十四の名前。
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub enum Effect {
    #[serde(rename = "State")]
    State,
    #[serde(rename = "Log")]
    Log,
    #[serde(rename = "Console.Read")]
    ConsoleRead,
    #[serde(rename = "Console.Write")]
    ConsoleWrite,
    #[serde(rename = "File.Read")]
    FileRead,
    #[serde(rename = "File.Write")]
    FileWrite,
    #[serde(rename = "Process.Run")]
    ProcessRun,
    #[serde(rename = "Process.Exit")]
    ProcessExit,
    #[serde(rename = "Process.Environment")]
    ProcessEnvironment,
    #[serde(rename = "Clock.Time")]
    ClockTime,
    #[serde(rename = "Random.Generate")]
    RandomGenerate,
    #[serde(rename = "Http.Connect")]
    HttpConnect,
    #[serde(rename = "Http.Listen")]
    HttpListen,
    #[serde(rename = "Assert.Check")]
    AssertCheck,
}

impl Effect {
    /// 処理系の綴り。列挙の順序を表示の順序に使わない。
    pub const fn name(self) -> &'static str {
        match self {
            Self::State => "State",
            Self::Log => "Log",
            Self::ConsoleRead => "Console.Read",
            Self::ConsoleWrite => "Console.Write",
            Self::FileRead => "File.Read",
            Self::FileWrite => "File.Write",
            Self::ProcessRun => "Process.Run",
            Self::ProcessExit => "Process.Exit",
            Self::ProcessEnvironment => "Process.Environment",
            Self::ClockTime => "Clock.Time",
            Self::RandomGenerate => "Random.Generate",
            Self::HttpConnect => "Http.Connect",
            Self::HttpListen => "Http.Listen",
            Self::AssertCheck => "Assert.Check",
        }
    }
    /// 範囲（`bounds`）を取る名前か。
    pub const fn is_ranged(self) -> bool {
        matches!(self, Self::FileRead | Self::FileWrite | Self::HttpConnect)
    }
    /// 知らない名前は、空の集合へ読み替えずに拒む。
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "State" => Self::State,
            "Log" => Self::Log,
            "Console.Read" => Self::ConsoleRead,
            "Console.Write" => Self::ConsoleWrite,
            "File.Read" => Self::FileRead,
            "File.Write" => Self::FileWrite,
            "Process.Run" => Self::ProcessRun,
            "Process.Exit" => Self::ProcessExit,
            "Process.Environment" => Self::ProcessEnvironment,
            "Clock.Time" => Self::ClockTime,
            "Random.Generate" => Self::RandomGenerate,
            "Http.Connect" => Self::HttpConnect,
            "Http.Listen" => Self::HttpListen,
            "Assert.Check" => Self::AssertCheck,
            _ => return None,
        })
    }
}

/// 綴りの順に揃える。表明は表示と確認だけで省く。
pub fn names(effects: &BTreeSet<Effect>, include_assert: bool) -> Vec<String> {
    let mut names: Vec<_> = effects
        .iter()
        .filter(|e| include_assert || **e != Effect::AssertCheck)
        .map(|e| e.name().to_owned())
        .collect();
    names.sort();
    names
}

/// 今回の報告だけから起動の権限を作る。過去の広い許可は渡さない。
pub fn restricted_access(
    effects: &BTreeSet<Effect>,
    processor: &Path,
    allowed: &[std::path::PathBuf],
) -> RestrictedAccess {
    let mut programs = vec![processor.to_owned()];
    if effects.contains(&Effect::ProcessRun) {
        programs.extend_from_slice(allowed);
    }
    RestrictedAccess {
        write_project: effects.contains(&Effect::FileWrite),
        // `Http.Listen` は IP のすべてを許す（中継と並べない）。`Http.Connect` だけなら中継に通す
        // （設計書 03-02「Restricted mode policy」）。
        network: if effects.contains(&Effect::HttpListen) {
            RestrictedNetwork::AllIp
        } else if effects.contains(&Effect::HttpConnect) {
            RestrictedNetwork::Relay
        } else {
            RestrictedNetwork::None
        },
        programs,
        readable: ReadAccess::All,
        write_agents: false,
        replaceable_file: None,
    }
}

/// 検証済みの利用者の設定を、既定の確認なしの範囲と合わせる（設計書 03-03）。
pub fn scratch_auto_effects(configured: &[String]) -> BTreeSet<Effect> {
    [
        Effect::ConsoleWrite,
        Effect::Log,
        Effect::State,
        Effect::ProcessExit,
    ]
    .into_iter()
    .chain(configured.iter().filter_map(|name| Effect::from_name(name)))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::RestrictedNetwork;

    // 関門: 通信の方針を、エフェクトの名前だけで三つに決める（設計書 03-02「Restricted mode policy」）。
    #[test]
    fn restricted_access_maps_network_effects_to_the_three_policies() {
        let processor = Path::new("/opt/benitoite");
        for (effects, expected) in [
            (BTreeSet::new(), RestrictedNetwork::None),
            (
                BTreeSet::from([Effect::HttpConnect]),
                RestrictedNetwork::Relay,
            ),
            (
                BTreeSet::from([Effect::HttpListen]),
                RestrictedNetwork::AllIp,
            ),
            (
                BTreeSet::from([Effect::HttpConnect, Effect::HttpListen]),
                RestrictedNetwork::AllIp,
            ),
        ] {
            assert_eq!(
                restricted_access(&effects, processor, &[]).network,
                expected,
                "{effects:?}"
            );
        }
    }
}
