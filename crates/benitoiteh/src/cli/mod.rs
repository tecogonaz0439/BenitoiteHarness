//! 引数を解釈し、出力と終了状態を決める（設計書 05-01「Command-line forms」「Exit status」）。

mod acp;
pub mod args;
mod doctor;
mod exec;
mod login;
mod panic;
mod sessions;
mod signals;
mod text;
mod tui;

use std::io::{self, Write};
use std::process::ExitCode;

enum CliError {
    Usage,
    Auth(crate::auth::AuthError),
    Arguments(args::ArgsError),
    Output(io::Error),
    Startup(exec::StartupError),
    Preparation(exec::PreparationError),
    Agent(crate::agent::AgentError),
}

/// プロセスの引数を処理し、CLI の終了状態を返す。
pub fn main() -> ExitCode {
    if let Some(kind) = std::env::args_os()
        .next()
        .as_deref()
        .and_then(crate::askpass::helper::kind)
    {
        return crate::askpass::helper::run(kind);
    }
    let mut args = std::env::args_os().skip(1);
    let argument = args.next();
    // panic hook と通常の引数の解釈より先に補助の入口を分ける（設計書 03-02「How the sandbox is applied」）。
    #[cfg(target_os = "linux")]
    if argument.as_deref() == Some(std::ffi::OsStr::new("__sandbox")) {
        return crate::sandbox::run_helper(args);
    }
    if argument.as_deref() == Some(std::ffi::OsStr::new("__session")) {
        return crate::sandbox::session::run_helper(args);
    }
    if argument.as_deref() == Some(std::ffi::OsStr::new("__image")) {
        return crate::tools::run_image_helper(args);
    }
    // 主のプロセスは、環境に提供者のキーを持ち、記憶に会話と認証のトークンを持つ。ダンプできない形に
    // して、同じ利用者のほかのプロセス（外で動かすコマンドを含む）から /proc/<pid>/environ・mem を
    // 読ませず、ptrace で接続させない。execve の後の子には及ばない（設計書 03-02「Protecting the main process」）。
    #[cfg(target_os = "linux")]
    if let Err(error) =
        rustix::process::set_dumpable_behavior(rustix::process::DumpableBehavior::NotDumpable)
    {
        let _shown = writeln!(io::stderr().lock(), "{}", text::not_dumpable(&error));
        return ExitCode::from(2);
    }
    panic::install(None, None);
    match run(argument, args) {
        Ok(status) => ExitCode::from(status),
        Err(error) => {
            let error = if let CliError::Preparation(failure) = error {
                for diagnostic in failure.diagnostics {
                    let _shown = crate::ui::ExecOutput::diagnostic(&diagnostic);
                }
                CliError::Startup(failure.error)
            } else {
                error
            };
            let (message, status) = match error {
                CliError::Auth(error) => (error.to_string(), ExitCode::FAILURE),
                CliError::Usage => (text::INVALID_ARGUMENTS.to_owned(), ExitCode::from(2)),
                CliError::Arguments(error) => (error.to_string(), ExitCode::from(2)),
                CliError::Output(error) => (text::output_error(&error), ExitCode::FAILURE),
                CliError::Preparation(error) => (text::startup_error(&error), ExitCode::from(2)),
                CliError::Startup(error) => (text::startup_error(&error), ExitCode::from(2)),
                CliError::Agent(error) => (text::agent_error(&error), ExitCode::FAILURE),
            };
            let message = crate::ui::terminal_text(&message, false);
            // 端末が切れた場合も、診断を書けないことでは終了状態を上書きしない。
            let _shown = writeln!(io::stderr().lock(), "{message}");
            status
        }
    }
}

fn run(
    argument: Option<std::ffi::OsString>,
    args: impl Iterator<Item = std::ffi::OsString>,
) -> Result<u8, CliError> {
    // 非 UTF-8 の引数も panic させず、使い方の誤りとして扱う（設計書 05-01「Exit status」）。
    let Some(argument) = argument else {
        return tui::run(args::ExecArgs::parse_interactive(args).map_err(CliError::Arguments)?);
    };
    if argument == "doctor" {
        return doctor::run(args);
    }
    if argument == "sessions" {
        return sessions::run(args);
    }
    if argument == "debug" {
        let mut args = args;
        if args.next().as_deref() != Some(std::ffi::OsStr::new("prompt-input")) {
            return Err(CliError::Usage);
        }
        let options = args::ExecArgs::parse_preview(args).map_err(CliError::Arguments)?;
        return exec::run(options);
    }
    if argument == "login" || argument == "logout" {
        return login::run(args, argument == "logout");
    }
    if argument == "acp" {
        let arguments = args.collect::<Vec<_>>();
        if arguments.len() == 1 && arguments.first().is_some_and(|arg| arg == "--help") {
            io::stdout()
                .lock()
                .write_all(text::HELP.as_bytes())
                .map_err(CliError::Output)?;
            return Ok(0);
        }
        let options = args::ExecArgs::parse_acp(arguments).map_err(CliError::Arguments)?;
        return acp::run(options);
    }
    if argument == "exec" {
        let arguments = args.collect::<Vec<_>>();
        if arguments.len() == 1 && arguments.first().is_some_and(|arg| arg == "--help") {
            io::stdout()
                .lock()
                .write_all(text::HELP.as_bytes())
                .map_err(CliError::Output)?;
            return Ok(0);
        }
        let options = args::ExecArgs::parse(arguments).map_err(CliError::Arguments)?;
        return exec::run(options);
    }
    if argument != "--help" && argument != "--version" && argument != "--licenses" {
        return tui::run(
            args::ExecArgs::parse_interactive(std::iter::once(argument).chain(args))
                .map_err(CliError::Arguments)?,
        );
    }
    if args.count() != 0 {
        return Err(CliError::Usage);
    }
    let output = match argument.to_str() {
        Some("--version") => text::version(),
        Some("--help") => text::HELP.to_owned(),
        _ => return Err(CliError::Usage),
    };
    io::stdout()
        .lock()
        .write_all(output.as_bytes())
        .map_err(CliError::Output)?;
    Ok(0)
}

// XDG の付け替えでも普段の秘密を公開せず、exec と doctor で共有する（設計書 03-02「Policy elements」）。
// 資格情報、パスワードの保管庫、シェルの履歴、ブラウザのプロファイルの組は、nono の既定の
// 拒否の組から採った（設計書 03-02「Home locations that are not readable」）。ない場所は方針を作るときに飛ばす。
const DENIED_HOME: &[&str] = &[
    ".config/benitoiteh",
    ".local/state/benitoiteh",
    // 資格情報
    ".ssh",
    ".gnupg",
    ".aws",
    ".azure",
    ".config/gcloud",
    ".gcloud",
    ".kube",
    ".docker",
    ".git-credentials",
    ".netrc",
    ".npmrc",
    ".bunfig.toml",
    ".config/bun/bunfig.toml",
    ".vault-token",
    ".credentials",
    ".secrets",
    ".keys",
    ".pki",
    ".terraform.d",
    ".config/op",
    ".env",
    ".envrc",
    // 道具が資格情報を平文のファイルに置く場所。一次資料で確かめたものだけを加えた
    // （設計書 03-02「Home locations that are not readable」）。
    ".cargo/credentials.toml",
    ".cargo/credentials",
    ".pypirc",
    ".gem/credentials",
    ".config/git/credentials",
    ".config/gh/hosts.yml",
    ".codex/auth.json",
    ".claude/.credentials.json",
    ".gemini/oauth_creds.json",
    // シェルの起動の設定。zsh がどの起動でも読む .zshenv は、PATH を保つため読めるままにする
    // （設計書 03-02「Home locations that are not readable」）。
    ".bashrc",
    ".bash_profile",
    ".bash_login",
    ".bash_logout",
    ".profile",
    ".zshrc",
    ".zprofile",
    ".zlogin",
    ".zlogout",
    ".config/fish",
    // パスワードの保管庫
    ".password-store",
    ".1password",
    ".op",
    ".local/share/keyrings",
    "Library/Keychains",
    "Library/Group Containers/2BUA8C4S2C.com.1password",
    "Library/Application Support/1Password",
    "Library/Containers/com.1password.1password",
    // シェルの履歴
    ".bash_history",
    ".zsh_history",
    ".history",
    ".python_history",
    // ブラウザのプロファイル
    ".config/google-chrome",
    ".config/chromium",
    ".mozilla/firefox",
    ".config/microsoft-edge",
    ".config/BraveSoftware",
    ".config/vivaldi",
    ".config/opera",
    "Library/Application Support/Google/Chrome",
    "Library/Application Support/Chromium",
    "Library/Application Support/Firefox",
    "Library/Application Support/Microsoft Edge",
    "Library/Application Support/Arc",
    "Library/Application Support/BraveSoftware",
    "Library/Application Support/Vivaldi",
    "Library/Application Support/com.operasoftware.Opera",
    "Library/Safari",
    "Library/Cookies",
];

fn denied_candidates(paths: &crate::config::paths::DataPaths) -> Vec<std::path::PathBuf> {
    let mut candidates = vec![paths.config_dir.clone(), paths.data_dir.clone()];
    candidates.extend(DENIED_HOME.iter().map(|name| paths.home.join(name)));
    candidates.sort();
    candidates.dedup();
    candidates
}
