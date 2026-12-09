//! テスト用の探査の結果を示す英文（設計書 07-01「Safety property tests」）。

pub const USAGE: &str = "Invalid sandbox-probe operation or arguments.";
/// `package` の操作が読む手順のファイルの名前。
pub const PACKAGE_STEPS: &str = ".probe-steps";
/// 手順の結果の印に書く成功の語。
pub const PACKAGE_OK: &str = "ok";
/// 手順の結果の印に書く失敗の語の前置き。
pub const PACKAGE_ERROR: &str = "error:";
/// `package` の手順の置き場所と書式。
pub const PACKAGE_STEPS_USAGE: &str = "The package operation reads .probe-steps in the working directory: one tab-separated step per line: write <path> <marker>, read <path> <marker>, read-content <path> <marker>, mkfifo <path> <marker> (Linux), open-write <path> <marker>, temp <marker>, or wait <milliseconds>.";
#[cfg(not(target_os = "linux"))]
pub const PACKAGE_UNSUPPORTED: &str = "mkfifo is unsupported on this OS.";
pub const OK: &str = "ok";
pub const CHILD_FAILED: &str = "child failed";
pub const FD_CLOSED: &str = "descriptor closed";
pub const READY: &str = "ready";
pub const WORKER_FAILED: &str = "A probe worker failed.";
pub const SOCKETPAIR_CONNECT_ALLOWED: &str =
    "socketpair unexpectedly connected to external socket.";
pub const SOCKETPAIR_SEND_REDIRECTED: &str = "socketpair sendto bypassed its peer socket.";

// P2-01 のプロセスの探査に使う英文。
pub const ECHO_STDERR: &str = "echo stderr\n";
#[cfg(target_os = "linux")]
pub const EXTRA_DESCRIPTOR: &str = "Unexpected inherited descriptor.";
#[cfg(target_os = "linux")]
pub const CONTROL_ACCESS: &str = "The helper control descriptors are accessible.";

#[cfg(target_os = "linux")]
pub const CAPABILITY_FIELDS: [&str; 5] = ["CapInh:", "CapPrm:", "CapEff:", "CapBnd:", "CapAmb:"];
