//! 検証した方針だけを生成し、JSON の読み戻しにも同じ検査を掛ける（設計書 03-02「Policy elements」）。

use std::collections::BTreeSet;
use std::fs;
use std::num::NonZeroU16;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize};

use super::{SandboxError, text};

/// 既定の守る名前。一時ディレクトリの削除もこの名前の項目を残す
/// （設計書 01-05「Session temp directory」）。`.agents` は、利用者が一回ごとに承認した実行でだけ外す
/// （設計書 03-02「Protecting .agents」）。
pub const PROTECTED_NAMES: [&str; 3] = [".git", ".benitoiteh", AGENTS];

/// エージェントの設定とスキルを置く名前。承認した実行でだけ守りを外せる。
pub const AGENTS: &str = ".agents";

/// 名前の一要素が、大小文字を区別しないファイルシステムで守る名前と同じ場所を指しうるか。
/// ASCII の大小文字に加え、macOS の APFS が `s` に畳む長い s（U+017F）も同じとみなす。
/// 2026-11-04 に macOS の実機で、U+0080 以降の文字のうち守る名前の文字と重なるのはこれだけと確かめた
/// （設計書 01-03「Path rules for write tools」）。
pub fn same_protected_name(name: &[u8], protected: &str) -> bool {
    let Ok(name) = std::str::from_utf8(name) else {
        return name.eq_ignore_ascii_case(protected.as_bytes());
    };
    let mut folded = name.chars().map(|character| match character {
        '\u{17f}' => 's',
        other => other.to_ascii_lowercase(),
    });
    let mut expected = protected
        .chars()
        .map(|character| character.to_ascii_lowercase());
    loop {
        match (folded.next(), expected.next()) {
            (None, None) => return true,
            (Some(left), Some(right)) if left == right => {}
            _ => return false,
        }
    }
}

/// 読み取りを許す範囲。どちらも `denied_read` を除く。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadAccess {
    /// ファイルシステムの全体。
    All,
    /// 列挙したディレクトリの下だけ。
    Roots(Vec<PathBuf>),
}

/// 子孫にも適用するプログラムの起動の制限。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProgramAccess {
    /// ファイルの一覧では制限しない。書ける場所での実行の拒否は別の要素である。
    Unrestricted,
    /// 列挙した実のパスだけ。
    Only(Vec<PathBuf>),
}

/// 方針の入力。`SandboxPolicy::new` で検証して使う。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyConfig {
    /// 読み取りを許す範囲。
    pub readable: ReadAccess,
    /// 配下を含まず、そのパスだけの読み取り。Linux では通常のファイルに限る。
    #[serde(default)]
    pub readable_files: Vec<PathBuf>,
    /// 配下のデータの読み取りだけを許し、実行可能なマッピングは許さない場所。
    #[serde(default)]
    pub readable_data_roots: Vec<PathBuf>,
    /// macOS で配下を含まずメタデータだけを許すパス。Linux の stat は制限されない。
    #[serde(default)]
    pub readable_metadata: Vec<PathBuf>,
    /// 読み取りを拒む実のパス。
    pub denied_read: Vec<PathBuf>,
    /// この根の下のどの深さでも、秘密の名前（`.env` など）を読ませない場所（設計書 03-02「Restricted mode policy」）。
    /// macOS の Seatbelt の正規表現の規則で掛ける。Linux は名前の形で拒めないので使わず、起動のときに
    /// 探して `denied_read` に加える仕組みだけで守る。
    #[serde(default)]
    pub secret_name_roots: Vec<PathBuf>,
    /// 書き込みを許すディレクトリ。require_writable が偽なら空に限る。
    pub writable: Vec<PathBuf>,
    /// この一つの通常のファイルの置き換えだけを許す（設計書 03-02「Policy elements」）。
    /// 書ける場所（writable）の外にあるファイルに、処理系の一時ファイルと rename だけを許す。
    /// macOS では Seatbelt の規則で掛け、Linux では同じパスを段の場所 S の写しへ重ねる。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaceable_file: Option<PathBuf>,
    /// 書ける場所を必須にするか。省略時も必須とする。
    #[serde(default = "default_require_writable")]
    pub require_writable: bool,
    /// 子のプロセスの作成を許すか（macOS の方針）。
    pub allow_fork: bool,
    /// 各書ける場所の下で、作成と変更を拒む名前。
    pub protected_names: Vec<String>,
    /// IP の通信を許すか。外部の Unix IPC は常に拒む。
    pub allow_ip: bool,
    /// 手元の一つのポートへの外向きの接続の例外。`bash` と制限モードの中継が、中継の待ち受けの
    /// ポートへの接続を許すために使い、評価の実行器も、判定の宛先のポートに使う
    /// （実装プラン P5-34、2026-10-21 の決定）。
    #[serde(default)]
    pub allow_loopback_port: Option<NonZeroU16>,
    /// 通信を benitoiteh の中継にだけ通すか（設計書 03-02「Network relay」）。Linux では、ネットワークの
    /// 名前空間を分け、補助が名前空間の中で待ち受けて、その記述子を親へ渡す。`allow_ip` とは並べない。
    #[serde(default)]
    pub network_proxy: bool,
    /// 起動を許すプログラム。
    pub programs: ProgramAccess,
    /// 書ける場所での実行と実行可能なマッピングを拒むか。省略時も拒む。
    #[serde(default = "default_deny_exec_in_writable")]
    pub deny_exec_in_writable: bool,
}

fn default_require_writable() -> bool {
    true
}

fn default_deny_exec_in_writable() -> bool {
    // 方針の JSON で省略されても、制限モードの拒否を弱めない（設計書 03-02「Restricted mode policy」）。
    true
}

impl PolicyConfig {
    /// 書ける場所を持たず、子のプロセスの作成も許さない入力を作る。
    pub fn without_writable() -> Self {
        Self {
            require_writable: false,
            allow_fork: false,
            ..Self::new(Vec::new())
        }
    }

    /// 全体を読め、指定した場所にだけ書け、IP 通信と書ける場所での実行を拒む入力を作る。
    /// 守る名前は [`PROTECTED_NAMES`] とする。
    pub fn new(writable: Vec<PathBuf>) -> Self {
        Self {
            readable: ReadAccess::All,
            readable_files: Vec::new(),
            readable_data_roots: Vec::new(),
            readable_metadata: Vec::new(),
            denied_read: Vec::new(),
            secret_name_roots: Vec::new(),
            writable,
            replaceable_file: None,
            require_writable: true,
            allow_fork: true,
            protected_names: PROTECTED_NAMES.iter().map(|&name| name.into()).collect(),
            allow_ip: false,
            allow_loopback_port: None,
            network_proxy: false,
            programs: ProgramAccess::Unrestricted,
            deny_exec_in_writable: default_deny_exec_in_writable(),
        }
    }
}

/// 検証済みの方針。書ける場所での実行と実行可能なマッピングの可否を含む。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct SandboxPolicy(PolicyConfig);

impl SandboxPolicy {
    /// 正規の絶対パスと、指定した書ける場所の有無を確かめる。
    pub fn new(config: PolicyConfig) -> Result<Self, SandboxError> {
        let policy = Self(config);
        policy.validate()?;
        Ok(policy)
    }

    /// 検証済みの要素を参照する。
    pub fn config(&self) -> &PolicyConfig {
        &self.0
    }

    pub(super) fn validate(&self) -> Result<(), SandboxError> {
        let config = self.config();
        #[cfg(target_os = "linux")]
        reject_loopback_port(config)?;
        validate_replaceable_file(config)?;
        if config.require_writable == config.writable.is_empty() {
            return Err(SandboxError::InvalidPolicy(text::EMPTY_WRITABLE));
        }
        if config.network_proxy && config.allow_ip {
            return Err(SandboxError::InvalidPolicy(text::PROXY_WITH_IP));
        }
        for name in &config.protected_names {
            if name.is_empty()
                || name == "."
                || name == ".."
                || !name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
            {
                return Err(SandboxError::InvalidPolicy(text::INVALID_PROTECTED));
            }
        }
        if ![".git", ".benitoiteh"]
            .iter()
            .all(|required| config.protected_names.iter().any(|name| name == required))
        {
            return Err(SandboxError::InvalidPolicy(text::INVALID_PROTECTED));
        }
        for path in &config.writable {
            canonical_path(path)?;
            directory(path)?;
        }
        if let ReadAccess::Roots(roots) = &config.readable {
            for path in roots {
                canonical_path(path)?;
                directory(path)?;
            }
        }
        for path in &config.secret_name_roots {
            canonical_path(path)?;
            directory(path)?;
        }
        for path in &config.readable_data_roots {
            canonical_path(path)?;
            directory(path)?;
        }
        for path in &config.readable_files {
            canonical_path(path)?;
            #[cfg(target_os = "linux")]
            if !fs::metadata(path).map_err(SandboxError::Io)?.is_file() {
                return Err(SandboxError::InvalidPolicy(text::INVALID_PATH));
            }
        }
        for path in &config.readable_metadata {
            // /etc や /var のリンク自身にもメタデータを許す必要がある。
            // 読み取りの根と違い、リンク先の内容を読む権限は与えない（実装プラン P2-09）。
            canonical_syntax(path)?;
            let kind = fs::symlink_metadata(path)
                .map_err(SandboxError::Io)?
                .file_type();
            if !kind.is_symlink() && !kind.is_file() && !kind.is_dir() {
                return Err(SandboxError::InvalidPolicy(text::INVALID_PATH));
            }
        }
        for path in &config.denied_read {
            canonical_path(path)?;
            if config.writable.iter().any(|root| root.starts_with(path)) {
                return Err(SandboxError::InvalidPolicy(text::DENIED_WRITABLE));
            }
        }
        if let ProgramAccess::Only(paths) = &config.programs {
            for path in paths {
                canonical_path(path)?;
            }
        }
        Ok(())
    }
}

/// Linux で表せない例外を、通信の許可にも拒否にも黙って置き換えない。
#[cfg(target_os = "linux")]
pub(super) fn reject_loopback_port(config: &PolicyConfig) -> Result<(), SandboxError> {
    if config.allow_loopback_port.is_some() {
        return Err(SandboxError::InvalidPolicy(text::LOOPBACK_UNSUPPORTED));
    }
    Ok(())
}

/// 置き換えを許す一つのファイルを、実のパス、種類、名前、親、守る名前、書ける場所との関係で確かめる。
/// 親と補助の中の両方で同じ検査を通し、解決の食い違いで例外を別のファイルに当てない
/// （設計書 03-02「Policy elements」「Linux filesystem view」）。
pub(super) fn validate_replaceable_file(config: &PolicyConfig) -> Result<(), SandboxError> {
    use std::os::unix::fs::MetadataExt;

    let Some(path) = &config.replaceable_file else {
        return Ok(());
    };
    canonical_path(path)?;
    let metadata = fs::symlink_metadata(path).map_err(SandboxError::Io)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.nlink() > 1 {
        return Err(SandboxError::InvalidPolicy(text::INVALID_REPLACEABLE_FILE));
    }
    if path.file_name() != Some(std::ffi::OsStr::new("package.bnt")) {
        return Err(SandboxError::InvalidPolicy(text::INVALID_REPLACEABLE_FILE));
    }
    let parent = path
        .parent()
        .ok_or(SandboxError::InvalidPolicy(text::INVALID_REPLACEABLE_FILE))?;
    directory(parent)?;
    if path.components().any(|component| {
        config
            .protected_names
            .iter()
            .any(|name| super::same_protected_name(component.as_os_str().as_encoded_bytes(), name))
    }) {
        return Err(SandboxError::InvalidPolicy(text::INVALID_REPLACEABLE_FILE));
    }
    // 書ける場所の下なら、その場所の規則ですでに書ける。例外をそこへ重ねない。
    if config.require_writable && config.writable.iter().any(|root| path.starts_with(root)) {
        return Err(SandboxError::InvalidPolicy(text::INVALID_REPLACEABLE_FILE));
    }
    Ok(())
}

impl<'de> Deserialize<'de> for SandboxPolicy {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(PolicyConfig::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

pub(super) fn canonical_path(path: &Path) -> Result<(), SandboxError> {
    // Path の比較は途中の「.」などを無視するので、元の OS 文字列を比較する。
    // Seatbelt の照合先と入力が食い違う別名を許さない（設計書 03-02「How the sandbox is applied」）。
    canonical_syntax(path)?;
    let real = fs::canonicalize(path).map_err(SandboxError::Io)?;
    if real.as_os_str() != path.as_os_str() {
        return Err(SandboxError::InvalidPolicy(text::INVALID_PATH));
    }
    Ok(())
}

pub(super) fn canonical_syntax(path: &Path) -> Result<(), SandboxError> {
    let normalized: PathBuf = path.components().collect();
    if !path.is_absolute()
        || path.to_str().is_none()
        || normalized.as_os_str() != path.as_os_str()
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir | Component::CurDir))
    {
        return Err(SandboxError::InvalidPolicy(text::INVALID_PATH));
    }
    Ok(())
}

/// 書ける場所の根の `.git` がファイルなら、`gitdir:` の行が指すパス（根からの相対を解いたもの）を返す。
/// 実のパスへの変換とリンクの扱いは OS ごとに行う（設計書 03-02「Linux filesystem view」
/// 「Protecting .agents」）。
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) fn root_gitdir(root: &Path) -> Result<Option<PathBuf>, SandboxError> {
    let git = root.join(".git");
    match fs::symlink_metadata(&git) {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => return Ok(None),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(SandboxError::Io(error)),
    }
    let contents = fs::read_to_string(&git).map_err(SandboxError::Io)?;
    let target = contents
        .strip_prefix("gitdir:")
        .map(str::trim)
        .filter(|target| !target.is_empty() && !target.contains(['\n', '\r']))
        .ok_or(SandboxError::InvalidPolicy(text::INVALID_GITDIR))?;
    Ok(Some(root.join(target)))
}

/// `path` を含む最も深い書ける場所の根と `path` の間にある祖先を集める。根と、ほかの書ける場所の根は、
/// すでにマウントの場所なので加えない（設計書 03-02「Linux filesystem view」）。
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) fn pin_ancestors(path: &Path, roots: &[PathBuf], pinned: &mut BTreeSet<PathBuf>) {
    for ancestor in path.ancestors().skip(1) {
        if roots.iter().any(|root| root == ancestor)
            || !roots.iter().any(|root| ancestor.starts_with(root))
        {
            break;
        }
        pinned.insert(ancestor.to_path_buf());
    }
}

/// 書ける場所の中の要素にシンボリックリンクがあれば誤りにする。リンクを解いた後の名前で
/// 守る場所を判定すると、リンクの先へ書く道を見落とす（設計書 03-02「Protecting .agents」）。
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(super) fn check_links(path: &Path, writable: &[PathBuf]) -> Result<(), SandboxError> {
    let mut prefix = PathBuf::new();
    for component in path.components() {
        prefix.push(component);
        let metadata = match fs::symlink_metadata(&prefix) {
            Ok(metadata) => Some(metadata),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(SandboxError::Io(error)),
        };
        if let Some(metadata) = metadata
            && metadata.file_type().is_symlink()
            && writable.iter().any(|root| prefix.starts_with(root))
        {
            return Err(SandboxError::InvalidPolicy(text::WRITABLE_SYMLINK));
        }
    }
    Ok(())
}

pub(super) fn directory(path: &Path) -> Result<(), SandboxError> {
    if !fs::metadata(path).map_err(SandboxError::Io)?.is_dir() {
        return Err(SandboxError::InvalidPolicy(text::INVALID_DIRECTORY));
    }
    Ok(())
}
