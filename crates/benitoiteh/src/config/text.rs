//! 設定の診断を英語でまとめる（設計書 05-01「Settings files」、02-01「Authentication information」）。

pub const HOME_REQUIRED: &str = "HOME must name an absolute home directory";
pub const INVALID_PATH: &str = "configuration paths must be absolute";
pub const INVALID_ID: &str = "session ID must be a single path component";
pub const INVALID_CONFIG: &str = "invalid configuration (values omitted)";
pub const NO_PROVIDER: &str = "no provider selected; set default_provider or use --provider";
pub const INVALID_KEY_REF: &str =
    "api_key must contain exactly one nonempty env or command reference";
pub const KEY_UNAVAILABLE: &str = "API key environment variable is missing, empty, or not UTF-8";
pub const KEY_COMMAND: &str = "API key command failed";
pub const KEY_OUTPUT: &str = "API key command must return a nonempty UTF-8 first line";
pub const REDACTED: &str = "[REDACTED]";
pub const INVALID_PROGRAM: &str = "restricted.allowed_programs must contain absolute paths";
pub const INVALID_EFFECT: &str =
    "restricted.scratch_auto_effects contains an effect that cannot be allowed automatically";
pub const INVALID_VALUE: &str = "provider model, effort and base_url must not be empty";
pub const DIRECTORY_REQUIRED: &str = "configuration and writable roots must be directories";
pub const ROOT_OR_HOME: &str = "writable root is the filesystem root, home, or an ancestor of home";
pub const HOME_PRIVATE: &str = "writable root is inside a home dot directory or macOS Library";
pub const CONFIG_OR_DATA: &str = "writable root overlaps the configuration or data directory";
pub const PROJECT_TEMP: &str = "project and temporary directory overlap";

pub fn unknown_field(field: &str) -> String {
    if field == "pass_env" {
        return PASS_ENV_REMOVED.to_owned();
    }
    format!("unknown configuration field `{}`", field.escape_debug())
}

pub fn unknown_provider(name: &str) -> String {
    format!("unknown provider `{}`", name.escape_debug())
}

pub const EXEC_APPROVAL: &str = "exec only supports --approval never";
pub const ACP_RESTRICTED_APPROVAL: &str =
    "acp in restricted mode only supports --approval on-request or never";
pub const NORMAL_OPTIONS: &str = "--sandbox, --approval, and --no-sandbox require normal mode";
pub const WRITABLE_EXECUTABLE: &str = "writable root contains the benitoiteh executable";
pub const WRITABLE_TEMPORARY_ROOT: &str =
    "writable root is the temporary directory root or its ancestor";
/// 一時ディレクトリの根の下の場所を足す案（設計書 03-02「Writable-root check」）。
pub fn writable_temporary_root_hint(root: &std::path::Path) -> String {
    format!(
        "Add a directory under {} instead, such as {}.",
        root.display(),
        root.join("build").display()
    )
}

pub const RESUME_MODE: &str =
    "exec cannot resume a restricted session in normal mode; interactive confirmation is required.";

pub const INVALID_DOMAIN: &str = "Invalid web_fetch.allowed_domains entry. Use an ASCII domain name of at least two labels (punycode xn-- for international names), without a scheme, port, wildcard, or IP address.";

pub const INVALID_BENITOITE_PATH: &str = "benitoite.path must be an absolute path";
pub const INVALID_BUBBLEWRAP_PATH: &str = "sandbox.bubblewrap must be an absolute path";
pub const INVALID_NETWORK: &str = "normal.network must be true, false, or \"proxy\".";
pub const INVALID_NETWORK_DOMAIN: &str = "Invalid normal.allowed_domains entry. Use an ASCII domain name of at least two labels (punycode xn-- for international names), without a scheme, port, wildcard, or IP address.";
pub const INVALID_RESTRICTED_DOMAIN: &str = "Invalid restricted.allowed_domains entry. Use an ASCII domain name of at least two labels (punycode xn-- for international names), without a scheme, port, wildcard, or IP address.";
pub const INVALID_RELAY_LOOPBACK_PORT: &str =
    "restricted.relay_loopback_port must be a port number from 1 to 65535.";
pub const INVALID_TRUST_RECORD: &str =
    "The saved project trust decision is not valid; benitoiteh treats the project as undecided.";
pub const PASS_ENV_REMOVED: &str = "secrets.pass_env was replaced by environment.rules. Write the rules in order, for example rules = [\"allow *\", \"deny *TOKEN*\", \"allow GH_TOKEN\"].";
pub const RULE_UNKNOWN: &str =
    "unknown word; use allow <pattern>, deny <pattern> or set <NAME>=<value>";
pub const RULE_MALFORMED: &str = "malformed rule; put one space after the word, use a pattern without whitespace, = or NUL, and a set name of letters, digits and _ not starting with a digit";
pub const RULE_EMPTY_PATTERN: &str = "empty pattern";
pub const RULE_SET_FIXED: &str = "set cannot name a provider API key variable, an ACP client MCP variable, or a variable that benitoiteh sets itself";
pub const RULE_ALLOW_PROVIDER_KEY: &str =
    "allow without * cannot name a provider API key variable; benitoiteh never passes it";
pub const RULE_ALLOW_ACP_MCP: &str = "allow without * cannot name an ACP client MCP variable (T3_ACP_MCP_* or T3CODE_*); benitoiteh never passes it";

/// 値を含めないよう、行の位置と理由だけを示す。位置は 1 から数える。
pub fn invalid_rule(index: usize, reason: &str) -> String {
    format!(
        "environment.rules line {}: {reason}",
        index.saturating_add(1)
    )
}
pub const CHECK_FIX_POSITIVE: &str = "--max-check-fix and limits.max_check_fix must be at least 1.";
pub const INVALID_NOTIFY_COMMAND: &str = "notifications.command must name a program first.";
pub const INVALID_SUBMIT: &str = "tui.submit must be \"enter\" or \"ctrl-enter\".";

pub const WRITABLE_PROTECTED_NAME: &str =
    "A project cannot be created inside .git or .benitoiteh (case-insensitive)";

pub const CHATGPT_AUTH: &str =
    "ChatGPT authentication requires openai-responses and forbids base_url and api_key.";
