//! CLI に表示する英文をまとめる（設計書 06-01「Lints and implementation conventions」）。

/// 利用者向けのコマンドラインの一覧。
pub const HELP: &str = r#"Usage:
    benitoiteh [options] [request]
    benitoiteh exec [options] <request>
    benitoiteh acp [options]
    benitoiteh doctor [--project <dir>] [--json]
    benitoiteh sessions [--project <dir>] [--json]
    benitoiteh sessions export <ID>
    benitoiteh debug prompt-input [options] <request>
    benitoiteh login chatgpt
    benitoiteh logout chatgpt
    benitoiteh --help | --version | --licenses

Options (all entry points):
    --mode restricted|normal
    --project <dir>
    --provider <name>
    --model <name>
    --effort <value>
    --max-turns <n>
    --max-check-fix <n>
    --max-run-tokens <n>
    --sandbox read-only|workspace-write|danger-full-access
    --approval untrusted|on-request|never
    --no-sandbox

Options (interactive and exec):
    --resume <ID>
    --continue

Options (exec and acp):
    --allow <effects>
    --allow-agents-write
    --trust-project
    --project-parent <dir>
    --ephemeral

Options (exec only):
    --json
    --output-last-message <file>
    --output-schema <file>
    --relay-loopback-port <n>

Run `benitoiteh --help`, `benitoiteh exec --help`, or `benitoiteh acp --help` to show this message.
Use - as the exec request to read standard input.
In normal mode, exec accepts --approval never only.
Restricted mode rejects --sandbox and --no-sandbox for every entry point.
Restricted interactive and exec reject --approval.
In restricted mode, acp accepts --approval on-request or never, and rejects untrusted.
In restricted mode, exec and acp accept --allow and --project-parent.
--licenses is not available yet.
"#;

/// 使い方の誤りに共通の案内。
pub const INVALID_ARGUMENTS: &str = "benitoiteh: invalid arguments; use --help for usage";

/// Linux の制限モードが守る範囲の狭さ。`doctor` と起動の通知で同じ文を使う
/// （設計書 03-01「Scope of guarantees on Linux」）。
#[cfg(target_os = "linux")]
pub const LINUX_SCOPE: &str = "Linux protects .git and .benitoiteh at writable roots and existing nested directories (by default, three levels); newly created nested repositories are outside that protection, unlike macOS.";

/// 主のプロセスをダンプできない形にできなかったときの文言。
#[cfg(target_os = "linux")]
pub fn not_dumpable(error: &dyn std::fmt::Display) -> String {
    format!("benitoiteh: could not make the process non-dumpable: {error}")
}

/// 重複した指定を示す。
pub fn duplicate_option(option: &str) -> String {
    format!("benitoiteh: duplicate option {option}; use --help for usage")
}

/// ビルドしたパッケージの版を一行に整える。
pub fn version() -> String {
    format!("benitoiteh {}\n", env!("CARGO_PKG_VERSION"))
}

/// 出力に失敗した理由を案内に添える。
pub fn output_error(error: &std::io::Error) -> String {
    format!("benitoiteh: could not write output: {error}")
}

/// panic の内容を含めない診断。
pub const INTERNAL_ERROR: &str = "benitoiteh: internal error (panic)";
/// panic hook の中でシリアライズや共有ロックを要しない一行。
pub const PANIC_RECORD: &[u8] =
    b"{\"type\":\"error\",\"kind\":\"panic\",\"message\":\"benitoiteh: internal error (panic)\"}\n";

/// 起動の診断に実行ファイルの名前を添える。
pub fn startup_error(error: &impl std::fmt::Display) -> String {
    format!("benitoiteh: {error}")
}

/// 拒否されたプロジェクトの実のパスと、利用者が場所を選んだ方法を示す。
pub fn project_unusable(
    project: &std::path::Path,
    from_option: bool,
    error: &crate::config::writable::WritableError,
) -> String {
    let source = if from_option {
        "from --project"
    } else {
        "the current directory"
    };
    format!(
        "The project directory {} ({source}) cannot be used: {error}.",
        project.display()
    )
}

/// 起動を拒否した場所の代わりを指定する方法を案内する。
pub fn project_startup_error(
    project: &std::path::Path,
    from_option: bool,
    error: &crate::config::writable::WritableError,
) -> String {
    format!(
        "{} Pass --project <dir> to select a different project directory.",
        project_unusable(project, from_option, error)
    )
}

/// ループの診断に実行ファイルの名前を添える。
pub fn agent_error(error: &crate::agent::AgentError) -> String {
    format!("benitoiteh: {error}")
}

/// 読んだプロジェクト設定の場所を示す。
/// 信頼しないプロジェクトで読まなかったものと、信頼する方法。
pub fn project_untrusted(
    root: &std::path::Path,
    skills: bool,
    plugins: bool,
    prompts: bool,
    model: bool,
) -> String {
    let parts = [
        (skills, "project skills"),
        (plugins, "project plugins"),
        (prompts, "project prompt templates"),
        (model, "the project model setting"),
    ]
    .into_iter()
    .filter_map(|(present, name)| present.then_some(name))
    .collect::<Vec<_>>()
    .join(", ");
    format!(
        "Not loaded because {} is not trusted: {parts}. Start benitoiteh interactively in it to choose whether to trust it, or pass --trust-project to exec for one run.",
        root.display()
    )
}

/// 信頼して覚えた後に、信頼を要する置き場所が増えたので、この起動では信頼しなかった。
pub fn trust_locations_added(root: &std::path::Path, added: &[std::path::PathBuf]) -> String {
    let added = added
        .iter()
        .map(|location| location.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "{} was trusted before these locations appeared, so it is not trusted now: {added}. Start benitoiteh interactively in it to review them, or pass --trust-project to exec for one run.",
        root.display()
    )
}

/// 保存した信頼の決定を読めなかった。
pub fn trust_unreadable(root: &std::path::Path, error: &std::io::Error) -> String {
    format!(
        "Could not read the saved trust decision for {}: {error}",
        root.display()
    )
}

/// 信頼の決定を保存できなかった。この起動の答えは使う。
pub fn trust_unsaved(root: &std::path::Path, error: &std::io::Error) -> String {
    format!(
        "Could not save the trust decision for {}; it applies to this session only: {error}",
        root.display()
    )
}

pub fn project_loaded(root: &std::path::Path) -> String {
    format!(
        "Loaded project configuration: {}",
        root.join(".benitoiteh/config.toml").display()
    )
}

/// 設定全体を採用しなかった理由を示す。
pub fn project_ignored(error: &crate::config::ConfigError) -> String {
    format!("Ignoring project configuration: {error}")
}

/// 通信前に、選択された提供者とモデルを示す。
pub fn destination(destination: &crate::provider::Destination) -> String {
    format!(
        "Provider: {}; model: {}",
        destination.provider, destination.model
    )
}

/// 明示した許可によってサンドボックスなしで続けるときの通知。
pub const SANDBOX_DISABLED: &str =
    "Sandbox unavailable; continuing without a sandbox because --no-sandbox was specified.";

pub const PRIVATE_DIRECTORY: &str =
    "sandbox directories must be owned by the current user with mode 700";

pub fn sandbox_disabled(reason: &crate::sandbox::SandboxError) -> String {
    format!("{SANDBOX_DISABLED} Reason: {reason}")
}

pub const RESUME_PROJECT: &str = "--project does not match the recorded session project directory.";

/// 再開する ID とプロジェクトを一行で示す。
pub fn resuming(id: &crate::session::SessionId, project: &std::path::Path) -> String {
    format!("Resuming session {id}; project: {}", project.display())
}

/// 端末以外からの対話の起動を拒む。
pub const TERMINAL_REQUIRED: &str =
    "Interactive mode requires terminal input and output; use benitoiteh exec instead.";
/// モードの変更を拒否した通常終了。
pub const MODE_CHANGE_DECLINED: &str = "Resume in normal mode was declined.";
/// 制限モードで変化した処理系の確認を拒否した通常終了。
pub const PROCESSOR_CHANGE_DECLINED: &str =
    "Start with the changed benitoite executable was declined.";
/// 非対話の制限モードで、前回と違う処理系の実行ファイルを拒む。
pub const PROCESSOR_CHANGED: &str = "The benitoite executable SHA-256 differs from the previous session in this project; run interactively to confirm this change in restricted mode.";

pub fn checkpoint_before_rewind(checkpoint: &str) -> String {
    format!("Checkpoint before rewind: {checkpoint}")
}

pub const SESSION_PATH_CHANGED: &str = "A fixed session path now resolves to a different location.";

pub const ALLOW_RESTRICTED: &str = "benitoiteh: --allow is available only in restricted mode.";

pub const PROJECT_PARENT_RESTRICTED: &str =
    "--project-parent is available only in restricted exec mode.";
pub const PROJECT_PARENT_DIRECTORY: &str = "--project-parent must name an existing directory.";
pub const RELAY_LOOPBACK_PORT_RESTRICTED: &str =
    "--relay-loopback-port is available only in restricted exec mode.";

pub fn forked(source: &crate::session::ForkedFrom, id: &crate::session::SessionId) -> String {
    format!(
        "Forked session {} at node {} into session {id}.",
        source.session, source.node
    )
}
pub fn fork_retained(id: &crate::session::SessionId) -> String {
    format!("The forked session {id} was retained; preparation failed.")
}

/// fork で引き継ぐ提供者の設定が削除された場合は、別の提供者へ切り替えない。
pub const FORK_PROVIDER_MISSING: &str = "The current provider is no longer configured.";

pub const CHATGPT_NOT_SIGNED_IN: &str = "Not signed in to ChatGPT. Run benitoiteh login chatgpt.";
pub const CHATGPT_STORAGE: &str =
    "Could not read saved ChatGPT authorization securely. Run benitoiteh login chatgpt.";

pub const CHATGPT_DESTINATION: &str = "ChatGPT authentication requires https://api.openai.com/v1.";

/// 出力の型のファイルを使えない（設計書 05-01「exec output」）。
pub fn invalid_output_schema(path: &std::path::Path, reason: &str) -> String {
    format!(
        "benitoiteh: cannot use {} as --output-schema: {reason}",
        path.display()
    )
}
pub const SCHEMA_NOT_OBJECT: &str = "the file must contain a JSON object of at most 1 MiB";
