//! パスをパラメータで渡す Seatbelt の方針を作る（設計書 03-02「How the sandbox is applied」「Policy elements」）。

use std::ffi::OsString;

#[cfg(target_os = "macos")]
use super::{PolicyConfig, SandboxError, text};
use super::{ProgramAccess, ReadAccess, SandboxPolicy};
#[cfg(target_os = "macos")]
use std::collections::BTreeSet;
#[cfg(target_os = "macos")]
use std::path::Path;

/// Seatbelt の方針の文と `sandbox-exec -D` に渡す値。
#[derive(Debug)]
pub struct SeatbeltProfile {
    /// パスの文字列を含まない方針の文。
    pub source: String,
    /// 名前と値の対。方針の文とは別の引数で渡す。
    pub parameters: Vec<(String, OsString)>,
    /// 拒否の記録に付く、この方針だけの印（設計書 03-02「Detecting denials」）。
    pub denial_tag: String,
}

/// 拒む規則に付ける印。Seatbelt は、この値を拒否の記録の末尾に足す。
/// 2026-11-05 に、オーケストレータが macOS 27.2 の `sandbox-exec` で、`deny default` と個別の
/// `deny` の規則の両方で、`log show` が読む記録の末尾に印が付くことを確かめた。
const DENIAL_MESSAGE: &str = "(with message (param \"DENIAL_TAG\"))";

/// 起動ごとの印。秘密ではなく、ほかの起動の記録と分けるためだけに使うので、乱数を得られなければ
/// 時刻とプロセスの番号で代える。
fn denial_tag() -> String {
    let mut random = [0_u8; 16];
    if getrandom::fill(&mut random).is_err() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        random = (now ^ u128::from(std::process::id())).to_ne_bytes();
    }
    format!("benitoiteh-denial-{:032x}", u128::from_ne_bytes(random))
}

impl SeatbeltProfile {
    fn parameter(&mut self, name: String, value: impl Into<OsString>) -> String {
        self.parameters.push((name.clone(), value.into()));
        format!("(param \"{name}\")")
    }
}

/// 秘密の名前（[`crate::tools::exclude::secret_component`] と同じ規則。`.git` は除く）。
/// どの深さでも、最後の要素がこの名前のファイルとディレクトリを読ませる対象から外す。
const SECRET_NAME_PATTERN: &str = "([.]env|[.]env[.][^/]*|[^/]*[.](pem|key|p12|pfx)|id_(rsa|ecdsa|ed25519)[^/]*|[.]ssh|[.]gnupg|[.]aws|[.]netrc|[.]git-credentials)";
/// 秘密の名前の例外。例と見本の `.env` と、処理系が読む Benitoite のソース（設計書 03-02「Restricted mode policy」）。
const SECRET_EXCEPTION_PATTERN: &str = "([.]env[.](example|sample)|[^/]*[.]bnt)";

fn protected_name_pattern(name: &str) -> String {
    // 検証済みの ASCII の名前だけを受け取り、正規表現の文字を値から持ち込ませない。
    // 大文字小文字を区別しない FS の別名も保護する（実装プラン P1-07「守る場所の判定」）。
    let mut pattern = String::new();
    for character in name.chars() {
        if character.is_ascii_alphabetic() {
            pattern.push('[');
            pattern.push(character.to_ascii_lowercase());
            pattern.push(character.to_ascii_uppercase());
            pattern.push(']');
        } else if character == '.' {
            pattern.push_str("[.]");
        } else {
            pattern.push(character);
        }
    }
    pattern
}

/// 書ける場所の中で、守る名前（根の直下と 3 段までの深さ）がシンボリックリンクなら起動しない。
/// Seatbelt の守りは、リンクを解いた後のパスに名前を当てるので、リンクの先（例: `.agents -> tools/agents`）
/// を守らない。Linux と同じく閉じる側に倒す（設計書 03-02「Linux filesystem view」「Protecting .agents」）。
#[cfg(target_os = "macos")]
pub(super) fn reject_protected_links(config: &PolicyConfig) -> Result<(), SandboxError> {
    for root in &config.writable {
        scan_protected_links(config, root, 1)?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn scan_protected_links(config: &PolicyConfig, dir: &Path, depth: u8) -> Result<(), SandboxError> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(SandboxError::Io(error)),
    };
    for entry in entries {
        let entry = entry.map_err(SandboxError::Io)?;
        // lstat の結果で辿るので、リンクの先の木は探さない。
        let file_type = entry.file_type().map_err(SandboxError::Io)?;
        let name = entry.file_name();
        if config
            .protected_names
            .iter()
            .any(|protected| super::same_protected_name(name.as_encoded_bytes(), protected))
        {
            if file_type.is_symlink() {
                return Err(SandboxError::InvalidPolicy(text::WRITABLE_SYMLINK));
            }
        } else if depth < 3 && file_type.is_dir() {
            scan_protected_links(config, &entry.path(), depth.saturating_add(1))?;
        }
    }
    Ok(())
}

/// 書ける場所の根の `.git` ファイルが指す、書ける場所の中のディレクトリの実のパス。Seatbelt の規則は
/// 名前で `.git` を守るので、別の名前の指す先（`gitdir: metadata`）は別に拒む。リンクを解いた実のパスに
/// 規則を当てる。Linux と同じく、入れ子の `.git` ファイルと `commondir` は辿らない
/// （設計書 03-02「Protecting .agents」）。
#[cfg(target_os = "macos")]
pub(super) fn gitdir_targets(
    config: &PolicyConfig,
) -> Result<Vec<std::path::PathBuf>, SandboxError> {
    let mut targets = Vec::new();
    for root in &config.writable {
        let Some(target) = super::policy::root_gitdir(root)? else {
            continue;
        };
        // 指す先が書ける場所の外にあっても、書ける場所の中の要素にリンクがあれば起動しない。
        // リンクを許すと、指す先の名前を後からディレクトリに替えて、指す先を書ける場所の中へ
        // 移せる（設計書 03-02「Protecting .agents」）。
        super::policy::check_links(&target, &config.writable)?;
        let real = std::fs::canonicalize(&target).map_err(SandboxError::Io)?;
        if config.writable.iter().any(|root| real.starts_with(root)) {
            targets.push(real);
        }
    }
    Ok(targets)
}

/// 書ける場所の根と gitdir の指す先の間にある祖先の実のパス。祖先の付け替えを
/// Seatbelt の `literal` の拒否で止める（設計書 03-02「Protecting .agents」）。
#[cfg(target_os = "macos")]
pub(super) fn gitdir_ancestors(
    config: &PolicyConfig,
    targets: &[std::path::PathBuf],
) -> BTreeSet<std::path::PathBuf> {
    let mut ancestors = BTreeSet::new();
    for target in targets {
        super::policy::pin_ancestors(target, &config.writable, &mut ancestors);
    }
    ancestors
}

impl SeatbeltProfile {
    /// 書ける場所の根と gitdir の指す先の間の祖先を、名前の付け替えごと拒む規則を足す。
    /// 規則は書ける場所を許す規則の後に置く。祖先の中への書き込みは狭めない
    /// （設計書 03-02「Protecting .agents」）。
    #[cfg(target_os = "macos")]
    pub(super) fn deny_ancestor_renames(&mut self, paths: &BTreeSet<std::path::PathBuf>) {
        for (i, path) in paths.iter().enumerate() {
            let param = self.parameter(format!("GITDIR_ANCESTOR_{i}"), path.as_os_str());
            self.source.push_str(&format!(
                "(deny file-write* (literal {param}) {DENIAL_MESSAGE})\n"
            ));
        }
    }

    /// 指したディレクトリの下への書き込みを拒む規則を足す。書ける場所を許す規則の後に置く。
    #[cfg(target_os = "macos")]
    pub(super) fn deny_writes(&mut self, paths: &[std::path::PathBuf]) {
        for (i, path) in paths.iter().enumerate() {
            let param = self.parameter(format!("GITDIR_{i}"), path.as_os_str());
            self.source.push_str(&format!(
                "(deny file-write* (subpath {param}) {DENIAL_MESSAGE})\n"
            ));
        }
    }
}

impl SandboxPolicy {
    /// 検証した方針から Seatbelt の文とパラメータを作る。
    pub fn seatbelt_profile(&self) -> SeatbeltProfile {
        let tag = denial_tag();
        let mut profile = SeatbeltProfile {
            source: String::from(
                "(version 1)\n(deny default (with message (param \"DENIAL_TAG\")))\n\
                 ; 他のプロセスの引数と環境にある提供者のキーを読ませない（設計書 03-02）。\n\
                 (deny process-info* (with message (param \"DENIAL_TAG\")))\n\
                 (allow process-info* (target self))\n\
                 ; Rust の標準のライブラリが起動時にページの大きさを読むために必要。\n\
                 ; 拒否すると guard page の確保に失敗して SIGABRT になる。\n\
                 ; 2026-10-17 に、オーケストレータがこの sysctl だけで起動できることを確認した。\n\
                 (allow sysctl-read (sysctl-name \"hw.pagesize_compat\"))\n\
                 ; 2026-10-21 に、オーケストレータが sandbox-exec と /usr/bin/sort で実測した。\n\
                 ; 物理メモリの量とページの大きさは秘密を含まず、標準の道具の起動に必要。\n\
                 ; 両方を許したときだけ sort が警告なしで通り、各一名だけでは足りなかった。\n\
                 (allow sysctl-read (sysctl-name \"hw.memsize\"))\n\
                 (allow sysctl-read (sysctl-name \"hw.pagesize\"))\n\
                 ; 2026-11-16 に、macOS 27.2.1 で cargo build（std::thread::available_parallelism 等）が\n\
                 ; 並列数取得で EPERM になることを実測し、hw.ncpu 単体で通過を確認した。\n\
                 (allow sysctl-read (sysctl-name \"hw.ncpu\"))\n\
                 (allow signal (target pgrp))\n\
                 ; 上記四名以外の sysctl-read と、ネットワーク利用時の TLS 検証以外の mach-lookup は許さない。\n",
            ),
            parameters: vec![("DENIAL_TAG".to_owned(), tag.clone().into())],
            denial_tag: tag,
        };
        // 出力の破棄はどの方針でも許すが、通常のファイルへの書き込みは広げない
        // （設計書 03-02「Policy elements」）。
        profile.source.push_str(
            "(allow file-write-data (require-all (path \"/dev/null\") (vnode-type CHARACTER-DEVICE)))\n",
        );
        let config = self.config();
        if config.allow_fork {
            // 画像の補助には子孫の起動を許さない（設計書 01-03「Reading image files」）。
            profile.source.push_str("(allow process-fork)\n");
        }
        match &config.readable {
            ReadAccess::All => profile
                .source
                .push_str("(allow file-read* file-map-executable)\n"),
            ReadAccess::Roots(paths) => {
                for (i, path) in paths.iter().enumerate() {
                    let param = profile.parameter(format!("READ_{i}"), path.as_os_str());
                    profile.source.push_str(&format!(
                        "(allow file-read* file-map-executable (subpath {param}))\n"
                    ));
                }
            }
        }
        for (i, path) in config.readable_data_roots.iter().enumerate() {
            let param = profile.parameter(format!("READ_DATA_{i}"), path.as_os_str());
            profile
                .source
                .push_str(&format!("(allow file-read* (subpath {param}))\n"));
        }
        for (i, path) in config.readable_files.iter().enumerate() {
            let param = profile.parameter(format!("READ_FILE_{i}"), path.as_os_str());
            profile
                .source
                .push_str(&format!("(allow file-read* (literal {param}))\n"));
        }
        for (i, path) in config.readable_metadata.iter().enumerate() {
            let param = profile.parameter(format!("READ_METADATA_{i}"), path.as_os_str());
            profile
                .source
                .push_str(&format!("(allow file-read-metadata (literal {param}))\n"));
        }
        for (i, root) in config.secret_name_roots.iter().enumerate() {
            let param = profile.parameter(format!("SECRET_ROOT_{i}"), root.as_os_str());
            // 例外を許す規則を後に置くと、読める範囲の外まで読めるようにしうるので、拒む規則に
            // require-not で例外を組み込む。秘密のディレクトリの下は、例外の名前でも読ませない
            // （`.ssh/x.bnt` など。起動のときに探す仕組みと同じ結果にする）。
            profile.source.push_str(&format!(
                "(deny file-read* file-map-executable (require-all (regex (string-append \"^\" (regex-quote {param}) \"/(.*/)?{SECRET_NAME_PATTERN}$\")) (require-not (regex (string-append \"^\" (regex-quote {param}) \"/(.*/)?{SECRET_EXCEPTION_PATTERN}$\")))) {DENIAL_MESSAGE})\n\
                 (deny file-read* file-map-executable (regex (string-append \"^\" (regex-quote {param}) \"/(.*/)?{SECRET_NAME_PATTERN}/\")) {DENIAL_MESSAGE})\n"
            ));
        }
        for (i, path) in config.denied_read.iter().enumerate() {
            let param = profile.parameter(format!("DENIED_READ_{i}"), path.as_os_str());
            profile.source.push_str(&format!(
                "(deny file-read* file-map-executable (subpath {param}) {DENIAL_MESSAGE})\n"
            ));
        }
        match &config.programs {
            ProgramAccess::Unrestricted => profile.source.push_str("(allow process-exec)\n"),
            ProgramAccess::Only(paths) => {
                for (i, path) in paths.iter().enumerate() {
                    let param = profile.parameter(format!("EXEC_{i}"), path.as_os_str());
                    profile.source.push_str(&format!(
                        "(allow process-exec file-map-executable (literal {param}))\n"
                    ));
                }
            }
        }
        for (i, path) in config.writable.iter().enumerate() {
            let param = profile.parameter(format!("WRITE_{i}"), path.as_os_str());
            profile
                .source
                .push_str(&format!("(allow file-write* (subpath {param}))\n"));
            if config.deny_exec_in_writable {
                profile.source.push_str(&format!(
                    "(deny process-exec file-map-executable (subpath {param}) {DENIAL_MESSAGE})\n"
                ));
            }
            for (j, name) in config.protected_names.iter().enumerate() {
                let protected =
                    profile.parameter(format!("PROTECTED_{i}_{j}"), protected_name_pattern(name));
                // パスは regex-quote で引用し、守る名前は検証済みのパターンを別の値として渡す。
                // パスの引用は OS 付属の com.apple.CommCenter.sb の home-regex を参照した。
                profile.source.push_str(&format!(
                    "(deny file-write* (regex (string-append \"^\" (regex-quote {param}) \"/(.*/)?\" {protected} \"(/|$)\")) {DENIAL_MESSAGE})\n"
                ));
            }
        }
        // 書ける場所の外の一つのファイルの置き換えは、処理系の一時ファイルの作成と rename だけを
        // literal と正規表現で許す。例外のファイルは検証で書ける場所の外に限るので、書ける場所ごとの
        // 守る名前の拒否の後ろに置いても弱めない。gitdir の拒否はこの後に足す。
        if let Some(path) = &config.replaceable_file {
            let file = profile.parameter("REPLACEABLE_FILE".to_owned(), path.as_os_str());
            profile
                .source
                .push_str(&format!("(allow file-write* (literal {file}))\n"));
            if let Some(parent) = path.parent() {
                let parent = profile.parameter("REPLACEABLE_PARENT".to_owned(), parent.as_os_str());
                // 処理系 v0.0.15 の一時ファイルの名前。生の文字列にして、SBPL の
                // 文字列の逃げ字と正規表現の逃げ字を混ぜない（設計書 03-02「Policy elements」）。
                let pattern = r#"#"/\.package\.bnt\.package-[0-9]+$""#;
                profile.source.push_str(&format!(
                    "(allow file-write* (regex (string-append \"^\" (regex-quote {parent}) {pattern})))\n"
                ));
            }
        }
        if config.allow_ip {
            // IP 通信を許すときだけシステムの本物の mDNSResponder ソケットでの名前解決を許し、
            // 他の外部 Unix IPC および非 IP / プロキシ経路での DNS 持ち出しは許さない（設計書 03-02）。
            profile.source.push_str(
                "(allow network-outbound (remote ip \"*:*\"))\n\
                 (allow network-inbound (local ip \"*:*\"))\n\
                 (allow network-bind (local ip \"*:*\"))\n\
                 (allow network-outbound (literal \"/private/var/run/mDNSResponder\"))\n",
            );
        }
        if let Some(port) = config.allow_loopback_port {
            // SBPL は localhost とポートで外向きの接続だけを絞る。
            // bind・inbound・Unix IPC（mDNSResponder を含む）は既定の拒否を保つ（実装プラン P5-34）。
            profile.source.push_str(&format!(
                "(allow network-outbound (remote ip \"localhost:{port}\"))\n"
            ));
        }
        if config.allow_ip || config.allow_loopback_port.is_some() {
            // IP 通信とプロキシ経由 HTTPS で TLS 証明書検証に要るサービスだけ許す（2026-11-16 macOS 27.2.1 で実測）。
            profile.source.push_str(
                "(allow mach-lookup (global-name \"com.apple.trustd\") (global-name \"com.apple.trustd.agent\") (global-name \"com.apple.TrustEvaluationAgent\"))\n",
            );
        }
        profile
    }
}
