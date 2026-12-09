//! サンドボックスの誤りの英文をまとめる（設計書 03-02）。

pub const INVALID_PATH: &str = "Sandbox paths must be canonical, absolute UTF-8 paths.";
pub const EMPTY_WRITABLE: &str = "A sandbox needs at least one writable directory.";
pub const INVALID_DIRECTORY: &str = "Sandbox roots must be directories.";
pub const INVALID_PROTECTED: &str = "Protected names must be single components using only ASCII letters, digits, '.', '-' or '_', and include .git and .benitoiteh.";
pub const DENIED_WRITABLE: &str = "A denied path must not contain a writable root.";
#[cfg(target_os = "linux")]
pub const WRITABLE_HELPER: &str = "The sandbox helper must be outside every writable root.";
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub const WRITABLE_SYMLINK: &str =
    "A protected or denied path must not pass through a symlink in a writable root.";
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub const INVALID_GITDIR: &str = "A root .git file must contain a valid gitdir: path.";
#[cfg(target_os = "linux")]
pub const INVALID_DENIED_TYPE: &str = "A denied path must be a directory or a regular file.";
#[cfg(target_os = "linux")]
pub const WRITABLE_COVER: &str = "The cover file must be outside every writable root.";
#[cfg(target_os = "linux")]
pub const INVALID_COVER: &str = "The cover must be an empty regular file with mode 000.";
#[cfg(target_os = "linux")]
pub const AVAILABILITY: &str = "availability";
#[cfg(target_os = "linux")]
pub const PROBE_FAILED: &str = "Unexpected sandbox probe exit status";
pub const UNAVAILABLE: &str = "The OS sandbox is unavailable.";
pub const IO: &str = "Could not prepare the OS sandbox:";
pub const SETUP: &str = "Sandbox setup failed at";
pub const SECRET_LINK: &str = "Restricted mode denies reading secret names, and this secret-named link points to the project, the temporary directory or a parent of them, so nothing could run. Remove or rename the link:";
pub const SESSION_USAGE: &str = "Expected __session [--rlimit-cpu SECONDS] [--rlimit-fsize BYTES] -- <absolute program> [arguments].";
pub const SESSION_ABSOLUTE_PROGRAM: &str = "The session helper requires an absolute program path.";
pub const SESSION_SETSID: &str = "Could not create a new session:";
pub const SESSION_LIMITS: &str = "Could not set session resource limits:";
pub const SESSION_EXEC: &str = "Could not execute the session program:";
#[cfg(target_os = "linux")]
pub const POLICY: &str = "policy";
#[cfg(target_os = "linux")]
pub const HELPER_USAGE: &str =
    "Expected __sandbox <policy JSON> -- <absolute program> [arguments].";
#[cfg(target_os = "linux")]
pub const DESCRIPTORS: &str = "descriptors";
#[cfg(target_os = "linux")]
pub const EXTRA_FD: &str =
    "An inherited descriptor other than standard input/output/error is open.";
#[cfg(target_os = "linux")]
pub const NO_NEW_PRIVS: &str = "no_new_privs";
#[cfg(target_os = "linux")]
pub const LANDLOCK: &str = "Landlock";
#[cfg(target_os = "linux")]
pub const SECCOMP: &str = "seccomp";
#[cfg(target_os = "linux")]
pub const EXEC: &str = "exec";
#[cfg(target_os = "linux")]
pub const ABI_REQUIRED: &str = "The required Landlock ABI is unavailable (minimum V3).";
#[cfg(target_os = "linux")]
pub const NOT_ENFORCED: &str = "The mandatory Landlock ruleset was not fully enforced.";
#[cfg(target_os = "linux")]
pub const INVALID_ABI: &str = "required_landlock_abi must be an unsigned integer of at least 3.";

#[cfg(target_os = "linux")]
pub const INVALID_PROGRAM: &str = "An executable allowlist entry must be a regular file.";

#[cfg(target_os = "linux")]
pub const CONTROL: &str =
    "Expected a Unix stream control socket and exactly one standard input descriptor.";
#[cfg(target_os = "linux")]
pub const DUMPABLE: &str = "dumpable";

#[cfg(target_os = "linux")]
pub const PLACEHOLDERS: &str = "placeholders";
#[cfg(target_os = "linux")]
pub const INVALID_PLACEHOLDERS: &str = "The placeholders directory must be a real directory owned by the effective user with no group or other permissions.";
#[cfg(target_os = "linux")]
pub const WRITABLE_PLACEHOLDERS: &str =
    "The placeholders directory must be outside every writable root.";

#[cfg(target_os = "linux")]
pub const SETUID_BUBBLEWRAP: &str = "must not have the setuid bit set.";
#[cfg(target_os = "linux")]
pub const NOT_REGULAR_BUBBLEWRAP: &str = "must be a regular file.";
#[cfg(target_os = "linux")]
pub const INVALID_BUBBLEWRAP_PATH: &str = "bubblewrap path must be an absolute path.";
#[cfg(target_os = "linux")]
pub const WRITABLE_BUBBLEWRAP: &str =
    "The bubblewrap executable must be outside every writable root.";
#[cfg(target_os = "linux")]
pub const CAPABILITIES: &str = "capabilities";
#[cfg(target_os = "linux")]
pub const REMAINING_CAPABILITIES: &str = "The sandbox helper must have empty effective, permitted, inheritable and ambient capability sets.";

#[cfg(target_os = "linux")]
/// 版の不一致と、受け取った標準出力を診断に残す。
pub fn bubblewrap_version(stdout: &[u8]) -> String {
    format!(
        "Expected exactly one 'bubblewrap X.Y.Z' line with a newline and version 0.8.0 or newer; received {:?}.",
        String::from_utf8_lossy(stdout)
    )
}

#[cfg(target_os = "linux")]
/// 版の確認の異常終了と、受け取った標準エラー出力を示す。
pub fn bubblewrap_version_failed(
    bwrap: &std::path::Path,
    status: std::process::ExitStatus,
    stderr: &[u8],
) -> String {
    format!(
        "{} --version failed with {status}; stderr: {:?}.",
        bwrap.display(),
        String::from_utf8_lossy(stderr)
    )
}

#[cfg(target_os = "linux")]
pub fn not_checked(name: &str) -> String {
    format!("{name}: not checked")
}

#[cfg(target_os = "linux")]
pub const BUBBLEWRAP: &str = "bubblewrap";
#[cfg(target_os = "linux")]
pub const USER_NAMESPACES: &str = "user namespaces";

#[cfg(target_os = "linux")]
pub const LOOPBACK_UNSUPPORTED: &str = "Port-scoped loopback access is unsupported on Linux.";

pub const INVALID_REPLACEABLE_FILE: &str = "replaceable_file must be a canonical regular file named package.bnt with one hard link, a writable parent directory, no protected path component, and no writable root above it.";
#[cfg(target_os = "linux")]
pub const INVALID_STAGE: &str = "the preview directory must be a canonical directory owned by this user with mode 700 outside the writable roots and the project root, and contain only package.bnt with one hard link";
#[cfg(target_os = "linux")]
pub const STAGE_REQUIRED: &str = "A preview directory is required when replaceable_file is set.";
#[cfg(target_os = "linux")]
pub const STAGE_UNEXPECTED: &str =
    "replaceable_file is required when a preview directory is given.";
#[cfg(target_os = "linux")]
pub const TOO_MANY_ARGUMENTS: &str = "The project root has too many entries to pass to bubblewrap without dropping any. Nothing was started.";
#[cfg(target_os = "linux")]
pub const POLICY_ARGUMENT_TOO_LARGE: &str =
    "The sandbox policy is too large for one argument. Nothing was started.";

// 通信の中継（設計書 03-02「Network relay」）。
pub const PROXY_WITH_IP: &str = "network_proxy cannot be combined with allow_ip.";
#[cfg(target_os = "linux")]
pub const PROXY_LISTENER: &str = "proxy listener";
pub const NETWORK_NOT_ALLOWED: &str =
    "the domain is not in normal.allowed_domains and was not approved";
/// 制限モードの門で、一覧にも許可にもない名前を断った理由（設計書 03-02「Network relay」）。
pub const RESTRICTED_NETWORK_NOT_ALLOWED: &str =
    "the domain is not in restricted.allowed_domains and was not approved";
/// 制限モードの門で、名指しの範囲がない IP の宛先を断った理由。
pub const RESTRICTED_NETWORK_IP_NOT_NAMED: &str =
    "IP addresses are relayed only when a confirmed Http.Connect range names them";
/// 制限モードの門で、名指しの範囲がない名前が私的なアドレスに解けたときの理由。
pub const RESTRICTED_NETWORK_PRIVATE_ADDRESS: &str = "the name resolves to a private or special-purpose address, and no confirmed Http.Connect range names it";
/// 制限モードの門で、正規化できない名前を断った理由。
pub const RESTRICTED_NETWORK_INVALID_HOST: &str =
    "only domain names, or hosts that a confirmed Http.Connect range names, are relayed";
pub const NETWORK_USER_DECLINED: &str = "the user declined";
pub const NETWORK_INVALID_HOST: &str =
    "only domain names are allowed, not IP addresses or invalid names";
pub const NETWORK_PRIVATE_ADDRESS: &str =
    "the name resolves to a private or special-purpose address";
pub const NETWORK_UNRESOLVED: &str = "the name could not be resolved";
pub const NETWORK_CONNECT_FAILED: &str = "the connection to the destination failed";
pub const NETWORK_TLS_WITHOUT_CONNECT: &str =
    "https:// requests must use CONNECT through the proxy";
pub const NETWORK_CREDENTIALS: &str = "URLs with user names or passwords are not relayed";
pub const NETWORK_BAD_REQUEST: &str = "benitoiteh: the proxy request was not understood";
pub const NETWORK_PROXY_AUTH: &str =
    "benitoiteh: the proxy requires the credentials from HTTPS_PROXY";
pub const NETWORK_BUSY: &str = "benitoiteh: too many proxy connections";

/// 断った宛先と理由。道具の結果と、子への応答の本文に使う。
/// v6 の宛先は、角括弧を付けて示す（設計書 03-02「Network relay」）。
pub fn network_denied(host: &str, port: u16, reason: &str) -> String {
    let shown = if host.parse::<std::net::Ipv6Addr>().is_ok() {
        format!("[{host}]")
    } else {
        host.to_owned()
    };
    format!("benitoiteh blocked network access to {shown}:{port}: {reason}.")
}

/// 確認の要約。許可はドメインのすべてのポートに効くので、そのことを示す（設計書 03-03「Network confirmation」）。
pub fn network_summary(host: &str, port: u16) -> String {
    format!(
        "Allow the command to connect to {host}:{port}? Allowing it covers every port of {host}."
    )
}

/// 制限モードの実行の途中の確認の要約。確かめる対象はシェルのコマンドでなくスクリプトである
/// （設計書 03-03「Network confirmation」）。
pub fn restricted_network_summary(host: &str, port: u16) -> String {
    format!(
        "Allow the script to connect to {host}:{port}? Allowing it covers every port of {host}."
    )
}
