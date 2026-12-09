//! 設定と安全の検査を終えてからセッションとループを起動する（設計書 05-01「exec output」「Exit status」）。

use std::fmt;
use std::fs::{DirBuilder, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::SystemTime;

use crate::agent::{Agent, AgentError, Outcome};
use crate::approval::{ApprovalPolicy, NonInteractiveApprover};
use crate::benitoite::{self, Processor, QueryContext, QueryLauncher};
use crate::config::credentials::CredentialError;
use crate::config::paths::DataPaths;
use crate::config::writable::{WritableError, validate_writable_with_executable};
use crate::config::{
    Approval, ConfigError, Mode, ProjectConfig, ReadConfig, Sandbox, UserConfig, child_environment,
};
use crate::context::{ContextError, Environment, instructions, skills};
use crate::provider::{AssistantPart, Item};
use crate::safe_fs::{self, SafeFsError, ScopeRoot};
use crate::sandbox::{self, SandboxError};
use crate::session::{self, Record, Session, SessionError, SessionId};
use crate::tools::{ShellContext, ToolContext, ToolError, exclude::ExcludeRules};
use crate::ui::ExecOutput;

use super::{CliError, args::ExecArgs, panic, signals::Signals, text};

pub(super) enum StartupError {
    Benitoite(benitoite::BenitoiteError),
    Skill(benitoite::BenitoiteError),
    Config(ConfigError),
    Credentials(CredentialError),
    Writable(WritableError),
    SafeFs(SafeFsError),
    Session(SessionError),
    Context(ContextError),
    Tools(ToolError),
    Agent(AgentError),
    Io(io::Error),
    Sandbox(SandboxError),
    Invalid(&'static str),
    Declined,
    ProcessorDeclined,
}

impl fmt::Display for StartupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Benitoite(e) => e.fmt(f),
            Self::Skill(e) => write!(
                f,
                "{}.",
                benitoite::skill::query_reason(e).trim_end_matches('.')
            ),
            Self::Config(e) => e.fmt(f),
            Self::Credentials(e) => e.fmt(f),
            Self::Writable(e) => e.fmt(f),
            Self::SafeFs(e) => e.fmt(f),
            Self::Session(e) => e.fmt(f),
            Self::Context(e) => e.fmt(f),
            Self::Tools(e) => e.fmt(f),
            Self::Agent(e) => e.fmt(f),
            Self::Io(e) => e.fmt(f),
            Self::Sandbox(e) => e.fmt(f),
            Self::Invalid(message) => f.write_str(message),
            Self::Declined => f.write_str(text::MODE_CHANGE_DECLINED),
            Self::ProcessorDeclined => f.write_str(text::PROCESSOR_CHANGE_DECLINED),
        }
    }
}

pub(super) fn chatgpt_tokens(
    resolved: &crate::config::ResolvedExec,
    paths: &DataPaths,
) -> Result<Option<crate::provider::openai_responses::ChatGptTokens>, StartupError> {
    if resolved.auth.is_none() {
        return Ok(None);
    }
    // 設定解析後の値も検査し、保存を開く前に送り先を固定する。
    if resolved.destination.base_url != "https://api.openai.com/v1" {
        return Err(StartupError::Invalid(text::CHATGPT_DESTINATION));
    }
    // Store::open はディレクトリを作るため、未ログインでは先に有無だけ調べる。
    match std::fs::symlink_metadata(paths.auth_dir.join("chatgpt.json")) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(StartupError::Invalid(text::CHATGPT_NOT_SIGNED_IN));
        }
        Err(_) => return Err(StartupError::Invalid(text::CHATGPT_STORAGE)),
        Ok(_) => {}
    }
    let store = crate::auth::Store::open(&paths.auth_dir)
        .map_err(|_| StartupError::Invalid(text::CHATGPT_STORAGE))?;
    let saved = store
        .load()
        .map_err(|_| StartupError::Invalid(text::CHATGPT_STORAGE))?;
    if saved
        .as_ref()
        .and_then(|saved| saved.tokens.as_ref())
        .is_none()
    {
        return Err(StartupError::Invalid(text::CHATGPT_NOT_SIGNED_IN));
    }
    Ok(Some(crate::provider::openai_responses::ChatGptTokens::new(
        store,
        crate::auth::Endpoints::official(),
    )))
}

/// 起動の誤りと、失敗する前に積んだ診断。raw の開始前にも呼び出し側で示す。
pub(super) struct PreparationError {
    pub error: StartupError,
    pub diagnostics: Vec<String>,
}

impl fmt::Display for PreparationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.error.fmt(f)
    }
}

/// 入力や端末への出力を行わない起動の結果。/new でも作り直せる。
pub(super) struct Prepared {
    pub agent: Agent,
    pub session: Session,
    pub status: crate::ui::tui::Status,
    pub diagnostics: Vec<String>,
    pub panic_record: std::fs::File,
    /// 対話の画面の知らせ方（設計書 05-02「Notifications」）。
    pub notifications: crate::config::NotificationsConfig,
    /// 入力欄から依頼を送るキー（設計書 05-02「Input handling」）。
    pub tui: crate::config::TuiConfig,
    /// 外部のエディタと通知のコマンドの環境から除く、提供者のキーの変数（設定で参照したものを含む）。
    pub provider_keys: Vec<String>,
    /// ACP の `configOptions` や画像入力判定に使う提供者の通信の形・機能・承認方針。
    pub kind: crate::provider::AdapterKind,
    pub capabilities: crate::provider::Capabilities,
    pub approval: Approval,
}

/// 起動のときに利用者へ尋ねる、プロジェクトの信頼（設計書 03-01「Project trust」）。
#[derive(Clone)]
pub(super) struct TrustRequest {
    /// 決定を覚える根（git のリポジトリの根か、リポジトリの外ならプロジェクトのディレクトリ）。
    pub root: PathBuf,
    /// 信頼を要する置き場所の、根からの相対のパス。
    pub locations: std::collections::BTreeSet<PathBuf>,
    /// 前に信頼して覚えたときになかった置き場所。尋ね直すときだけ空でない。
    pub added: Vec<PathBuf>,
    pub skills: bool,
    pub plugins: bool,
    /// 範囲の中に `.agents/prompts` がある（設計書 05-02「User-defined commands」）。
    pub prompts: bool,
    pub model: bool,
}

/// 信頼の確認への答え。真が信頼する。`Remember` は保存し、`Session` はこの起動だけに使う。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TrustAnswer {
    Remember(bool),
    Session(bool),
}

/// 記録した制限モードから通常モードへの変更。
pub(super) struct ModeChange {
    pub session_id: SessionId,
}

/// 制限モードで前回記録から変わった処理系の実行ファイル（設計書 04-01）。
pub(super) struct ProcessorChange {
    pub path: PathBuf,
    pub previous_version: String,
    pub previous_sha256: String,
    pub current_version: String,
    pub current_sha256: String,
}

/// 起動時に利用者の確認を求める各場面の応答窓口。
pub(super) struct StartupPrompts<'a> {
    pub mode_change: &'a mut dyn FnMut(&ModeChange) -> bool,
    pub processor_change: &'a mut dyn FnMut(&ProcessorChange) -> bool,
    pub trust: &'a mut dyn FnMut(&TrustRequest) -> Option<TrustAnswer>,
}

pub(super) fn with_noninteractive_prompts<T>(run: impl FnOnce(StartupPrompts<'_>) -> T) -> T {
    let mut mode_change = |_: &ModeChange| false;
    let mut processor_change = |_: &ProcessorChange| false;
    let mut trust = |_: &TrustRequest| Some(TrustAnswer::Session(false));
    run(StartupPrompts {
        mode_change: &mut mode_change,
        processor_change: &mut processor_change,
        trust: &mut trust,
    })
}

/// /new で固定する安全の値。設定の既定値より優先する。
#[derive(Clone, Debug)]
pub(super) struct SessionOverrides {
    mode: Mode,
    project: PathBuf,
    sandbox: Sandbox,
    sandbox_disabled: bool,
    approval: Approval,
    safety: crate::agent::SessionSafety,
    benitoite_path: Option<PathBuf>,
    forked_from: Option<session::ForkedFrom>,
    // URL とキーを別の時点から組み合わせないよう、固定するのは名前だけとする。
    provider_model: Option<(String, String)>,
    fork_session: Option<Session>,
    /// 同じ画面の前の起動で決めた信頼と、そのときの置き場所。根が同じときだけ使う。
    project_trust: Option<crate::agent::ProjectTrust>,
}

impl From<&crate::agent::AgentStatus> for SessionOverrides {
    fn from(current: &crate::agent::AgentStatus) -> Self {
        Self {
            mode: current.mode,
            project: current.project.clone(),
            sandbox: current.sandbox,
            sandbox_disabled: current.sandbox_disabled,
            approval: current.approval,
            safety: current.safety.clone(),
            benitoite_path: current.benitoite_path.clone(),
            forked_from: None,
            provider_model: None,
            fork_session: None,
            project_trust: current.project_trust.clone(),
        }
    }
}

type InitializedProcessor = (Arc<Processor>, Arc<benitoite::skill::SkillDocuments>);
type OptionalProcessor = (
    Option<Arc<Processor>>,
    Option<Arc<benitoite::skill::SkillDocuments>>,
);

fn initialize_skill(processor: Processor) -> Result<InitializedProcessor, StartupError> {
    let processor = Arc::new(processor);
    let documents = Arc::new(benitoite::skill::SkillDocuments::from_processor(
        Arc::clone(&processor),
    ));
    let skill = documents
        .document("SKILL.md", &AtomicBool::new(false))
        .map_err(StartupError::Skill)?;
    benitoite::skill::skill_parts(skill.text()).map_err(StartupError::Skill)?;
    Ok((processor, documents))
}

fn select_processor(
    mode: Mode,
    result: Result<InitializedProcessor, StartupError>,
    diagnostics: &mut Vec<String>,
) -> Result<OptionalProcessor, StartupError> {
    match result {
        Ok((processor, skill)) => Ok((Some(processor), Some(skill))),
        Err(error) if mode == Mode::Normal => {
            diagnostics.push(format!("{} {error}", benitoite::text::DISABLED));
            Ok((None, None))
        }
        Err(error) => Err(error),
    }
}

/// 依頼を読まず、診断と panic 用の記述子を呼び出す側へ返す。
pub(super) fn prepare(
    args: &ExecArgs,
    overrides: Option<&SessionOverrides>,
    paths: &DataPaths,
    check_sandbox: impl FnOnce(&Path, &Path, &Path) -> Result<(), SandboxError>,
    query_launcher: QueryLauncher,
    prompts: StartupPrompts<'_>,
) -> Result<Prepared, PreparationError> {
    let mut diagnostics = Vec::new();
    let result = (|| {
        safe_fs::verify_platform_support(&paths.temporary_root).map_err(StartupError::SafeFs)?;
        let mut user = UserConfig::load(&paths.config_file).map_err(StartupError::Config)?;
        let mut args = args.clone();
        if let Some(fixed) = overrides {
            user.benitoite.path.clone_from(&fixed.benitoite_path);
            args.mode = Some(fixed.mode);
            args.project = Some(fixed.project.clone());
            if let Some((provider, model)) = &fixed.provider_model {
                if !user.providers.contains_key(provider) {
                    return Err(StartupError::Invalid(text::FORK_PROVIDER_MISSING));
                }
                args.provider = Some(provider.clone());
                args.model = Some(model.clone());
            }
            user.normal.network = if fixed.safety.network_proxy {
                crate::config::NetworkAccess::Proxy
            } else if fixed.safety.network {
                crate::config::NetworkAccess::On
            } else {
                crate::config::NetworkAccess::Off
            };
            user.normal
                .writable_roots
                .clone_from(&fixed.safety.writable_roots);
            user.restricted
                .allowed_programs
                .clone_from(&fixed.safety.allowed_programs);
            user.restricted
                .scratch_auto_effects
                .clone_from(&fixed.safety.scratch_auto_effects);
            user.restricted.relay_loopback_port =
                crate::config::RelayLoopbackPort::new(fixed.safety.relay_loopback_port);
            if fixed.mode == Mode::Normal {
                args.sandbox = Some(fixed.sandbox);
                args.no_sandbox = fixed.sandbox_disabled;
                args.approval = Some(fixed.approval);
            } else {
                args.sandbox = None;
                args.approval = None;
                args.no_sandbox = false;
            }
        }
        let args = &args;
        let policy = args.policy();
        // 出力の型は、セッションを作る前に読んで確かめる（設計書 05-01「exec output」）。
        let output_schema = args
            .output_schema
            .as_deref()
            .map(read_output_schema)
            .transpose()?;
        let cwd = std::env::current_dir().map_err(StartupError::Io)?;
        let opened = if let Some(session) = overrides.and_then(|fixed| fixed.fork_session.as_ref())
        {
            Some(session.clone())
        } else if let Some(id) = &args.resume {
            let id = id.parse::<SessionId>().map_err(StartupError::Session)?;
            Some(Session::open(paths, &id).map_err(StartupError::Session)?)
        } else if args.continue_session {
            Some(
                session::continue_session(paths, args.project.as_deref().unwrap_or(&cwd))
                    .map_err(StartupError::Session)?,
            )
        } else {
            None
        };
        let resume = opened
            .as_ref()
            .map(Session::take_resume_state)
            .transpose()
            .map_err(StartupError::Session)?;
        if let (Some(state), Some(project)) = (&resume, &args.project) {
            let requested = std::fs::canonicalize(project).map_err(StartupError::Io)?;
            let recorded = std::fs::canonicalize(&state.project_dir).map_err(StartupError::Io)?;
            if requested != recorded {
                return Err(StartupError::Invalid(text::RESUME_PROJECT));
            }
        }
        let requested = resume
            .as_ref()
            .map(|state| state.project_dir.as_path())
            .or(args.project.as_deref())
            .unwrap_or(&cwd);
        let root = ScopeRoot::open(requested).map_err(StartupError::SafeFs)?;
        let mut project = ProjectConfig::load(&root);
        if project.read {
            diagnostics.push(text::project_loaded(root.real_path()));
        }
        if let Some(error) = &project.error {
            diagnostics.push(text::project_ignored(error));
        }
        // プロジェクトの Skill・プラグイン・モデルの指定は、信頼の確認の後にだけ使う。
        // 除外を足すだけの read.exclude は守りを強める向きなので、いつも使う（設計書 03-01「Project trust」）。
        let resources =
            skills::project_resources(root.real_path(), &paths.home, &user.skills, &user.plugins);
        let model = project.config.model.is_some();
        let mut locations = resources.locations;
        if model && let Ok(relative) = root.real_path().strip_prefix(&resources.root) {
            locations.insert(relative.join(".benitoiteh/config.toml"));
        }
        let request = TrustRequest {
            root: resources.root.clone(),
            locations,
            added: Vec::new(),
            skills: resources.skills,
            plugins: resources.plugins,
            prompts: resources.prompts,
            model,
        };
        let mut project_prompts = request.prompts;
        let project_trust = if request.skills || request.plugins || request.prompts || request.model
        {
            let decision = decide_trust(
                args,
                overrides,
                paths,
                &request,
                prompts.trust,
                &mut diagnostics,
            )?;
            if !decision.trusted {
                diagnostics.push(text::project_untrusted(
                    &request.root,
                    request.skills,
                    request.plugins,
                    request.prompts,
                    request.model,
                ));
                project.config.model = None;
                project_prompts = false;
                user.skills.project = false;
                user.plugins.project = false;
            }
            Some(decision)
        } else {
            None
        };
        let resolved = match &resume {
            Some(state) => user.resolve_resume(
                args,
                &project.config,
                &cwd,
                state,
                policy.startup_confirmations,
            ),
            None => user.resolve_exec(args, &project.config, &cwd),
        }
        .map_err(StartupError::Config)?;
        if (resolved.mode == Mode::Normal || !policy.preapproval_options) && args.allow.is_some() {
            return Err(StartupError::Invalid(text::ALLOW_RESTRICTED));
        }
        // 評価の例外の口は、制限モードの exec だけが使える。通常モードでは指定自体を
        // 使い方の誤りにする（設計書 05-01「Options」）。
        if (!policy.preapproval_options || resolved.mode != Mode::Restricted)
            && args.relay_loopback_port.is_some()
        {
            return Err(StartupError::Invalid(text::RELAY_LOOPBACK_PORT_RESTRICTED));
        }
        let project_parent = match &args.project_parent {
            Some(parent) => {
                if !policy.preapproval_options || resolved.mode != Mode::Restricted {
                    return Err(StartupError::Invalid(text::PROJECT_PARENT_RESTRICTED));
                }
                Some(
                    ScopeRoot::open(parent)
                        .map_err(|_| StartupError::Invalid(text::PROJECT_PARENT_DIRECTORY))?
                        .real_path()
                        .to_path_buf(),
                )
            }
            None => None,
        };
        if let Some(state) = &resume
            && state.mode == crate::session::RecordedMode::Restricted
            && resolved.mode == Mode::Normal
            && !overrides.is_some_and(|fixed| fixed.forked_from.is_some())
            && !(prompts.mode_change)(&ModeChange {
                session_id: opened
                    .as_ref()
                    .ok_or(StartupError::Invalid(text::RESUME_PROJECT))?
                    .id()
                    .clone(),
            })
        {
            return Err(StartupError::Declined);
        }
        let approval = match policy.runtime_approval {
            super::args::RuntimeApprovalPolicy::Tui => {
                if resolved.mode == Mode::Restricted {
                    Approval::OnRequest
                } else {
                    args.approval.unwrap_or(user.normal.approval)
                }
            }
            super::args::RuntimeApprovalPolicy::NeverOnly => Approval::Never,
            super::args::RuntimeApprovalPolicy::Acp => {
                if resolved.mode == Mode::Restricted {
                    args.approval.unwrap_or(Approval::OnRequest)
                } else {
                    args.approval.unwrap_or(user.normal.approval)
                }
            }
        };
        // 送らない要求には、認証の値を読まない（設計書 05-01「debug prompt-input」）。
        let chatgpt = if args.preview {
            None
        } else {
            chatgpt_tokens(&resolved, paths)?
        };
        diagnostics.push(text::destination(&resolved.destination));
        let key = resolved
            .api_key
            .as_ref()
            .filter(|_| !args.preview)
            .map(|key| key.resolve())
            .transpose()
            .map_err(StartupError::Credentials)?;
        let now = SystemTime::now();
        let id = match &opened {
            Some(session) => session.id().clone(),
            None => SessionId::generate(now).map_err(StartupError::Session)?,
        };
        // 再開のときは、代わりの名前を含め、セッションが実際に使う一時ディレクトリを調べる
        // （設計書 01-05「Session temp directory」）。
        let temporary = match &opened {
            Some(session) => session.temporary_dir().to_path_buf(),
            None => paths
                .temporary_dir(id.as_str())
                .map_err(StartupError::Config)?,
        };
        let additional = if resolved.mode == Mode::Normal {
            user.normal.writable_roots.as_slice()
        } else {
            &[]
        };
        let helper = std::env::current_exe()
            .and_then(std::fs::canonicalize)
            .map_err(StartupError::Io)?;
        let mut locations = validate_writable_with_executable(
            paths,
            root.real_path(),
            &temporary,
            additional,
            &helper,
        )
        .map_err(|error| match &error {
            WritableError::Rejected { path, .. } if path == root.real_path() => {
                StartupError::Io(io::Error::other(text::project_startup_error(
                    root.real_path(),
                    args.project.is_some(),
                    &error,
                )))
            }
            WritableError::Resolve { .. } | WritableError::Rejected { .. } => {
                StartupError::Writable(error)
            }
        })?;
        if let Some(fixed) = overrides
            && (locations.project != fixed.project
                || locations.additional != fixed.safety.writable_roots)
        {
            return Err(StartupError::Invalid(text::SESSION_PATH_CHANGED));
        }
        let allowed_programs = if resolved.mode == Mode::Restricted {
            user.restricted
                .allowed_programs
                .iter()
                .map(|path| {
                    benitoite::validate_executable_with_roots(
                        path,
                        &locations,
                        &user.normal.writable_roots,
                        true,
                    )
                    .map(|(path, _)| path)
                })
                .collect::<Result<Vec<_>, _>>()
                .map_err(StartupError::Benitoite)?
        } else {
            Vec::new()
        };
        if let Some(fixed) = overrides
            && allowed_programs != fixed.safety.allowed_programs
        {
            return Err(StartupError::Invalid(text::SESSION_PATH_CHANGED));
        }
        let cleanup = session::cleanup(paths, user.sessions.retention_days, now)
            .map_err(StartupError::Session)?;
        diagnostics.extend(cleanup.diagnostics());
        let session = match opened {
            Some(session) => {
                diagnostics.extend(session.startup_notices().iter().cloned());
                if let Some(source) = overrides.and_then(|fixed| fixed.forked_from.as_ref()) {
                    diagnostics.push(text::forked(source, session.id()));
                } else {
                    diagnostics.push(text::resuming(session.id(), root.real_path()));
                }
                session
            }
            None if args.ephemeral => {
                Session::create_ephemeral(paths, id).map_err(StartupError::Session)?
            }
            None => Session::create(paths, id).map_err(StartupError::Session)?,
        };
        let usage =
            session::storage_usage(paths, Some(session.id())).map_err(StartupError::Session)?;
        session.configure_budget(&usage);
        if let Some(warning) = usage.warning() {
            diagnostics.push(warning.to_owned());
        }
        // macOS の TMPDIR の /var という別名を Seatbelt に渡さない（設計書 03-02）。
        locations.temporary =
            std::fs::canonicalize(session.temporary_dir()).map_err(StartupError::Io)?;
        let scratch = private_directory(&session.directory().join("sandbox"))?;
        let placeholders = private_directory(&paths.data_dir.join("placeholders"))?;
        let candidates = super::denied_candidates(paths);
        let bubblewrap = user.sandbox.bubblewrap_path().to_path_buf();
        let fixed_disabled = overrides.is_some_and(|fixed| fixed.sandbox_disabled);
        let availability = if fixed_disabled {
            Ok(())
        } else {
            check_sandbox(&helper, &scratch, &bubblewrap)
        };
        let selected = args.sandbox.unwrap_or(user.normal.sandbox);
        if (resolved.mode == Mode::Restricted
            || (selected != Sandbox::DangerFullAccess && !args.no_sandbox))
            && let Err(error) = availability
        {
            return Err(StartupError::Sandbox(error));
        }
        let mut sandbox_disabled = fixed_disabled;
        if resolved.mode == Mode::Normal && args.no_sandbox && availability.is_err() {
            if let Err(error) = &availability {
                diagnostics.push(text::sandbox_disabled(error));
            }
            sandbox_disabled = true;
        }
        let image_helper_available = availability.is_ok() && !sandbox_disabled;
        let launcher = select_query_launcher(resolved.mode, sandbox_disabled);
        let mut processor_notices = Vec::new();
        let processor_result = if let Err(error) = availability
            && !sandbox_disabled
        {
            Err(benitoite::BenitoiteError::Sandbox(error))
        } else if overrides.is_some_and(|fixed| fixed.benitoite_path.is_none()) {
            Err(benitoite::BenitoiteError::Invalid(
                benitoite::text::NOT_FOUND,
            ))
        } else {
            Processor::inspect(
                user.benitoite.path.as_deref(),
                std::env::var_os("PATH").as_deref(),
                QueryContext {
                    helper: helper.clone(),
                    bubblewrap: bubblewrap.clone(),
                    scratch: scratch.clone(),
                    placeholders: placeholders.clone(),
                    env: child_environment(
                        std::env::vars_os(),
                        &user.referenced_env_vars(),
                        user.environment.rules(),
                        &locations.temporary,
                        launcher.environment_policy(),
                    ),
                    locations: locations.clone(),
                    writable_roots: user.normal.writable_roots.clone(),
                    denied_candidates: candidates.clone(),
                    launcher: match query_launcher {
                        // 起動の形の選択を終えた後にだけ、テスト実行ファイル用の形へ替える。
                        #[cfg(test)]
                        QueryLauncher::TestDirect => QueryLauncher::TestDirect,
                        QueryLauncher::Sandboxed | QueryLauncher::Unsandboxed => launcher,
                    },
                },
            )
        };
        let initialized = processor_result
            .map_err(StartupError::Benitoite)
            .and_then(initialize_skill);
        let (processor, skill) = select_processor(resolved.mode, initialized, &mut diagnostics)?;
        if let Some(processor) = &processor {
            if let Some(notice) = processor.version_warning() {
                processor_notices.push(notice);
            }
            let previous = if resume.is_some() {
                session::recorded_benitoite(paths, session.id())
            } else {
                session::previous_benitoite(paths, &locations.project, session.id())
            };
            let previous = match previous {
                Ok(previous) => previous,
                Err(SessionError::Json(_)) => {
                    diagnostics.push(benitoite::text::PREVIOUS_UNREADABLE.into());
                    None
                }
                Err(error) => return Err(StartupError::Session(error)),
            };
            if let Some(previous) = previous
                && !previous.sha256.is_empty()
                && previous.sha256 != processor.sha256
            {
                let notice = benitoite::text::changed(&previous.version, &processor.version);
                if resolved.mode == Mode::Restricted {
                    let change = ProcessorChange {
                        path: processor.path.clone(),
                        previous_version: previous.version,
                        previous_sha256: previous.sha256,
                        current_version: processor.version.clone(),
                        current_sha256: processor.sha256.clone(),
                    };
                    if !policy.startup_confirmations || overrides.is_some() {
                        diagnostics.push(notice);
                        return Err(StartupError::Invalid(text::PROCESSOR_CHANGED));
                    }
                    if !(prompts.processor_change)(&change) {
                        return Err(StartupError::ProcessorDeclined);
                    }
                }
                processor_notices.push(notice);
            }
        }
        diagnostics.extend(processor_notices.iter().cloned());
        let shell = if resolved.mode == Mode::Normal {
            let policy = if selected == Sandbox::DangerFullAccess || sandbox_disabled {
                None
            } else {
                sandbox::normal_policy(selected, &locations, user.normal.network, &candidates)
                    .map_err(StartupError::Sandbox)?
            };
            let policy_name = policy.as_ref().map(|_| selected.name());
            let mut env = child_environment(
                std::env::vars_os(),
                &user.referenced_env_vars(),
                user.environment.rules(),
                &locations.temporary,
                // 中継の方式は通信できる方針なので、通信できない印を付けない。
                policy.as_ref().map(|policy| {
                    (
                        selected.name(),
                        policy.config().allow_ip || policy.config().network_proxy,
                    )
                }),
            );
            // 中継の門はセッションの間で一つにし、このセッションに許したドメインを覚える。尋ねられるのは、
            // 方針が中継の確認を許し、承認の方針が never でないときだけ（設計書 03-02「Network relay」、05-03）。
            let network = policy
                .as_ref()
                .filter(|policy| policy.config().network_proxy)
                .map(|_| network_gate(&user, args.policy().network_proxy_prompts, approval))
                .transpose()?;
            // OS の制限が使えなくても、書く道具の確認には選んだ方針を使う。
            // （設計書 03-03「Approval policy in normal mode」）。
            let writable_roots = match selected {
                Sandbox::ReadOnly => vec![locations.temporary.clone()],
                Sandbox::WorkspaceWrite => {
                    let mut roots = vec![locations.project.clone(), locations.temporary.clone()];
                    roots.extend(locations.additional.iter().cloned());
                    roots
                }
                Sandbox::DangerFullAccess => Vec::new(),
            };
            let askpass = if user.secrets.askpass {
                // danger-full-access でも、補助をプロジェクトや一時領域の下に置かない。
                let mut roots = vec![locations.project.clone(), locations.temporary.clone()];
                roots.extend(locations.additional.iter().cloned());
                match crate::askpass::Broker::create(
                    &paths.temporary_root,
                    session.id().as_str(),
                    &helper,
                    &roots,
                    args.policy().askpass,
                ) {
                    Ok(broker) => {
                        if let Some(message) = broker.diagnostic() {
                            diagnostics.push(message.into());
                        }
                        broker.environment(&mut env);
                        Some(Arc::new(broker))
                    }
                    Err(error) => {
                        diagnostics.push(
                            if matches!(error, crate::askpass::AskpassError::UnownedParent(_)) {
                                error.to_string()
                            } else {
                                crate::askpass::text::DISABLED.into()
                            },
                        );
                        None
                    }
                }
            } else {
                None
            };
            Some(ShellContext {
                askpass,
                sandbox: selected,
                sandboxed: policy.is_some(),
                writable_roots,
                policy,
                policy_name,
                helper: helper.clone(),
                bubblewrap: bubblewrap.clone(),
                scratch: scratch.clone(),
                placeholders: placeholders.clone(),
                env,
                approval,
                network,
            })
        } else {
            None
        };
        let (writable, network) = if resolved.mode == Mode::Normal {
            match shell.as_ref().and_then(|shell| shell.policy.as_ref()) {
                Some(policy) => (policy.config().writable.clone(), policy.config().allow_ip),
                None => (Vec::new(), true),
            }
        } else {
            (
                vec![locations.project.clone(), locations.temporary.clone()],
                false,
            )
        };
        let panic_record = OpenOptions::new()
            .append(true)
            .open(session.directory().join("session.jsonl"))
            .map_err(StartupError::Io)?;
        let spill = session.directory().join("spill");
        let exclude = ExcludeRules::new(
            root.real_path(),
            paths,
            &spill,
            &resolved.read,
            &ReadConfig::default(),
        )
        .map_err(StartupError::Tools)?;
        let home = std::fs::canonicalize(&paths.home);
        let instructions = if resolved.mode == Mode::Normal && home.is_ok() {
            instructions::collect(
                resolved.mode,
                root.real_path(),
                &paths.instructions_file,
                home.as_deref().unwrap_or(&paths.home),
                &exclude,
            )
        } else {
            instructions::ProjectInstructions::default()
        };
        let (skills, skill_roots) = skills::collect(
            root.real_path(),
            &paths.home,
            &resolved.skills,
            &resolved.plugins,
            &exclude,
        );
        // 雛形は対話の画面のコマンドなので、exec と acp では読まない。
        let templates = if args.entrypoint == super::args::Entrypoint::Tui {
            crate::context::prompts::collect(
                &paths.config_dir.join("prompts"),
                root.real_path(),
                &paths.home,
                project_prompts,
                &exclude,
            )
        } else {
            crate::context::prompts::PromptTemplates::default()
        };
        diagnostics.extend(templates.notices.iter().cloned());
        let mut context = ToolContext::new(
            resolved.mode,
            root,
            ScopeRoot::open(session.temporary_dir()).map_err(StartupError::SafeFs)?,
            ScopeRoot::open(&spill).map_err(StartupError::SafeFs)?,
            exclude,
        )
        .with_skill_roots(skill_roots)
        .with_eval_switches(
            user.restricted.after_write_check,
            resolved.read_line_numbers,
        )
        .with_multiple_edits(user.edit.multiple)
        .with_project_creation(paths.clone(), helper.clone())
        .with_benitoite(processor.clone())
        .with_session(session.clone())
        .with_web_fetch(crate::tools::WebFetchContext {
            allowed_domains: user.web_fetch.allowed_domains.iter().cloned().collect(),
            client: crate::http::HttpClient::default(),
        });
        if image_helper_available {
            context = context.with_image_helper(crate::tools::ImageHelperContext {
                helper: helper.clone(),
                bubblewrap: bubblewrap.clone(),
                scratch: scratch.clone(),
                placeholders: placeholders.clone(),
                #[cfg(test)]
                test_command: None,
            });
        }
        if let Some(processor) = &processor {
            let processor = Arc::clone(processor);
            context = context.with_check_query(Arc::new(move |args, limits, cancelled| {
                processor.query(args, limits, cancelled)
            }));
        }
        if let Some(skill) = skill {
            context = context.with_skill(skill);
        }
        if resolved.mode == Mode::Restricted
            && let Some(processor) = &processor
        {
            context = context.with_run_context(benitoite::RunContext {
                scratch_auto_effects: benitoite::effects::scratch_auto_effects(
                    &user.restricted.scratch_auto_effects,
                ),
                test_timeout: std::time::Duration::from_secs(120),
                processor: processor.path.clone(),
                helper: helper.clone(),
                bubblewrap,
                scratch: scratch.clone(),
                placeholders: placeholders.clone(),
                env: child_environment(
                    std::env::vars_os(),
                    &user.referenced_env_vars(),
                    user.environment.rules(),
                    &locations.temporary,
                    Some(("restricted", false)),
                ),
                locations: locations.clone(),
                denied_candidates: candidates.clone(),
                allowed_programs: allowed_programs.clone(),
                network: restricted_network_gate(
                    &user,
                    args.policy().network_proxy_prompts,
                    approval,
                    args.relay_loopback_port
                        .or(user.restricted.relay_loopback_port.get()),
                ),
            });
        }
        let approval_policy = ApprovalPolicy {
            approval,
            sandbox: shell
                .as_ref()
                .map_or(Sandbox::WorkspaceWrite, |shell| shell.sandbox),
            sandboxed: shell.as_ref().is_none_or(|shell| shell.sandboxed),
        };
        if let Some(shell) = shell {
            context = context.with_shell(shell);
        }
        let mut environment =
            Environment::capture(&locations.project, resolved.mode, &writable, network, now)
                .map_err(StartupError::Context)?
                .with_project_instructions(instructions)
                .with_skills(skills);
        if let Some(processor) = &processor {
            environment = environment.with_benitoite_version(&processor.version);
        }
        for notice in processor_notices {
            environment = environment.with_startup_notice(notice);
        }
        if sandbox_disabled {
            environment = environment.with_startup_notice(text::SANDBOX_DISABLED);
        }
        // Linux の制限モードは、macOS より守る範囲が狭い。`doctor` と同じ文を起動の通知に示す
        // （設計書 03-01「Scope of guarantees on Linux」）。
        #[cfg(target_os = "linux")]
        if resolved.mode == Mode::Restricted {
            environment = environment.with_startup_notice(text::LINUX_SCOPE);
        }
        let api_key = key
            .map(|key| key.expose_secret().to_owned())
            .unwrap_or_default();
        let host = resolved
            .destination
            .base_url
            .parse::<crate::http::Uri>()
            .ok()
            .and_then(|uri| uri.host().map(str::to_owned))
            .ok_or(StartupError::Agent(AgentError::InvalidConfiguration))?;
        let status = crate::ui::tui::Status {
            mode: resolved.mode,
            provider: resolved.destination.provider.clone(),
            model: resolved.destination.model.clone(),
            host,
            sandbox: if resolved.mode == Mode::Restricted {
                "restricted".into()
            } else {
                args.sandbox.unwrap_or(user.normal.sandbox).name().into()
            },
            sandbox_disabled,
            context_window: resolved.capabilities.context_window,
            estimate: 0,
            templates: Arc::new(templates),
        };
        let normal_network = resolved.mode == Mode::Normal
            && user.normal.network == crate::config::NetworkAccess::On;
        let normal_proxy = resolved.mode == Mode::Normal
            && user.normal.network == crate::config::NetworkAccess::Proxy;
        let prepared_kind = resolved.kind;
        let prepared_capabilities = resolved.capabilities.clone();
        let mut config: crate::agent::AgentConfig = resolved.into();
        config.project_parent = project_parent;
        config.preapproval_overflow = if approval == Approval::Never {
            crate::agent::PreapprovalOverflow::Deny
        } else {
            crate::agent::PreapprovalOverflow::Ask
        };
        config.allow_effects = if config.mode == Mode::Restricted {
            match policy.runtime_approval {
                super::args::RuntimeApprovalPolicy::Tui => None,
                super::args::RuntimeApprovalPolicy::NeverOnly => {
                    Some(args.allow.clone().unwrap_or_default())
                }
                super::args::RuntimeApprovalPolicy::Acp => {
                    if approval == Approval::Never {
                        Some(args.allow.clone().unwrap_or_default())
                    } else {
                        args.allow.clone()
                    }
                }
            }
        } else {
            None
        };
        config.allow_agents_write = args.allow_agents_write;
        let mut agent = match resume {
            Some(state) => Agent::resume(
                config,
                api_key,
                context,
                environment,
                session.clone(),
                state,
            ),
            None => Agent::new(config, api_key, context, environment, session.clone()),
        }
        .map_err(StartupError::Agent)?;
        if let Some(source) = chatgpt {
            agent = agent
                .with_chatgpt_tokens(source)
                .map_err(StartupError::Agent)?;
        }
        agent = agent
            .with_output_schema(output_schema)
            .with_project_trust(project_trust)
            .with_approvals(Box::new(NonInteractiveApprover), approval_policy)
            .with_session_safety(crate::agent::SessionSafety {
                scratch_auto_effects: if status.mode == Mode::Restricted {
                    user.restricted.scratch_auto_effects.clone()
                } else {
                    vec![]
                },
                network: normal_network,
                network_proxy: normal_proxy,
                writable_roots: locations.additional,
                allowed_programs,
                relay_loopback_port: args
                    .relay_loopback_port
                    .or(user.restricted.relay_loopback_port.get()),
            });
        Ok(Prepared {
            agent,
            session,
            status,
            diagnostics: std::mem::take(&mut diagnostics),
            panic_record,
            notifications: user.notifications.clone(),
            tui: user.tui.clone(),
            provider_keys: crate::config::PROVIDER_KEY_ENV_VARS
                .iter()
                .map(|key| (*key).to_owned())
                .chain(user.referenced_env_vars())
                .collect(),
            kind: prepared_kind,
            capabilities: prepared_capabilities,
            approval,
        })
    })();
    result.map_err(|error| PreparationError { error, diagnostics })
}

// 解除を許すオプションと、実際に解除した状態を区別する
// （設計書 04-01「Starting the language implementation」）。テスト用の直接起動への差し替えより先に選ぶ。
fn select_query_launcher(mode: Mode, sandbox_disabled: bool) -> QueryLauncher {
    if mode == Mode::Normal && sandbox_disabled {
        QueryLauncher::Unsandboxed
    } else {
        QueryLauncher::Sandboxed
    }
}

// 新しい領域は 700 で作り、既存のものの権限や所有者を黙って変えない。
// 錠の差し替えを子から許さない（設計書 03-02「Linux filesystem view」）。
fn private_directory(path: &Path) -> Result<PathBuf, StartupError> {
    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(StartupError::Io(error)),
    }
    let metadata = std::fs::symlink_metadata(path).map_err(StartupError::Io)?;
    if !metadata.is_dir()
        || metadata.permissions().mode() & 0o7777 != 0o700
        || metadata.uid() != rustix::process::geteuid().as_raw()
    {
        return Err(StartupError::Io(io::Error::new(
            io::ErrorKind::PermissionDenied,
            text::PRIVATE_DIRECTORY,
        )));
    }
    std::fs::canonicalize(path).map_err(StartupError::Io)
}

pub(super) fn run(args: ExecArgs) -> Result<u8, CliError> {
    let signals = Signals::new().map_err(|error| CliError::Startup(StartupError::Io(error)))?;
    let Prepared {
        mut agent,
        session,
        diagnostics,
        panic_record,
        ..
    } = with_noninteractive_prompts(|prompts| {
        prepare(
            &args,
            None,
            &DataPaths::from_env()
                .map_err(|error| CliError::Startup(StartupError::Config(error)))?,
            sandbox::check_availability_with_bubblewrap,
            QueryLauncher::Sandboxed,
            prompts,
        )
        .map_err(CliError::Preparation)
    })?;
    panic::install(Some(panic_record), None);
    for diagnostic in diagnostics {
        ExecOutput::diagnostic(&diagnostic).map_err(CliError::Output)?;
    }
    let request = args
        .request
        .read(&mut io::stdin().lock())
        .map_err(CliError::Output)?;
    if args.preview {
        let preview = agent.preview_request(request).map_err(CliError::Agent)?;
        let mut stdout = io::stdout().lock();
        io::Write::write_all(&mut stdout, &preview_json(&preview))
            .and_then(|()| io::Write::write_all(&mut stdout, b"\n"))
            .map_err(CliError::Output)?;
        drop(agent);
        drop(session);
        panic::install(None, None);
        return Ok(0);
    }
    let mut output = ExecOutput::new(args.json);
    let (sender, receiver) = mpsc::sync_channel(64);
    let control = crate::agent::RunControl::without_steering(
        Arc::clone(&signals.cancel_step),
        Arc::clone(&signals.cancelled),
    );
    let (report, output_error) = thread::scope(|scope| {
        let worker = thread::Builder::new()
            .name("agent".into())
            .spawn_scoped(scope, || agent.run_controlled(request, control, sender))
            .map_err(CliError::Output)?;
        let mut output_error = None;
        for event in receiver {
            if output_error.is_none()
                && let Err(error) = output.event(&event)
            {
                signals.cancelled.store(true, Ordering::Release);
                signals.cancel_step.store(true, Ordering::Release);
                output_error = Some(error);
            }
            // 出力が閉じても受信を続け、ループが session_end を記録できるようにする。
        }
        let report = worker
            .join()
            .map_err(|_| CliError::Agent(AgentError::Worker))?
            .map_err(CliError::Agent)?;
        Ok((report, output_error))
    })?;
    let last_message = agent
        .conversation()
        .items
        .iter()
        .rev()
        .find_map(|item| match item {
            Item::AssistantTurn(turn) => Some(
                turn.parts
                    .iter()
                    .filter_map(|part| match part {
                        AssistantPart::Text(text) => Some(text.as_str()),
                        AssistantPart::Reasoning(_) | AssistantPart::ToolCall(_) => None,
                    })
                    .collect::<String>(),
            ),
            Item::UserMessage(_) | Item::ToolResult(_) => None,
        })
        .unwrap_or_default();
    let summary = Record::Summary {
        summary: report.summary,
    };
    session
        .writer()
        .and_then(|mut writer| writer.append(&summary))
        .map_err(|error| CliError::Agent(AgentError::Session(error)))?;
    if let Some(error) = output_error {
        return Err(CliError::Output(error));
    }
    if let Some(path) = args.output_last_message {
        // 利用者が指定した出力先は道具の範囲と別である。ファイルには制御文字も原文で残す。
        std::fs::write(path, &last_message).map_err(CliError::Output)?;
    }
    output
        .finish(&summary, &last_message)
        .map_err(CliError::Output)?;
    // hook はセッションの寿命を延ばさないが、次の呼び出しに記述子を残さない。
    panic::install(None, None);
    Ok(match report.outcome {
        Outcome::Completed => 0,
        Outcome::Failed => 1,
        Outcome::Cancelled => 130,
    })
}

/// `--output-schema` のファイルを、1 MiB までの JSON のオブジェクトとして読む。
/// 中身の JSON Schema としての正しさは提供者が確かめる。
fn read_output_schema(path: &Path) -> Result<serde_json::Value, StartupError> {
    use std::io::Read as _;
    let invalid = |reason: &str| {
        StartupError::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            text::invalid_output_schema(path, reason),
        ))
    };
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(1024 * 1024 + 1).read_to_end(&mut bytes))
        .map_err(|error| invalid(&error.to_string()))?;
    if bytes.len() > 1024 * 1024 {
        return Err(invalid(text::SCHEMA_NOT_OBJECT));
    }
    match serde_json::from_slice::<serde_json::Value>(&bytes) {
        Ok(value @ serde_json::Value::Object(_)) => Ok(value),
        Ok(_) | Err(_) => Err(invalid(text::SCHEMA_NOT_OBJECT)),
    }
}

/// 送らずに作った要求を、読みやすい JSON にする。本文が JSON でなければ文字列で示す。
fn preview_json(preview: &crate::provider::RequestPreview) -> Vec<u8> {
    let body = serde_json::from_slice::<serde_json::Value>(&preview.body).unwrap_or_else(|_| {
        serde_json::Value::String(String::from_utf8_lossy(&preview.body).into_owned())
    });
    let headers = preview
        .headers
        .iter()
        .map(|(name, value)| (name.clone(), serde_json::Value::String(value.clone())))
        .collect::<serde_json::Map<_, _>>();
    serde_json::to_vec_pretty(&serde_json::json!({
        "url": preview.url,
        "headers": headers,
        "body": body,
    }))
    .unwrap_or_default()
}

/// 中継の門を作る。macOS の待ち受けの合言葉は、呼び出しごとに bash の道具が作る。
fn network_gate(
    user: &UserConfig,
    interactive: bool,
    approval: Approval,
) -> Result<Arc<sandbox::proxy::NetworkGate>, StartupError> {
    let gate = sandbox::proxy::NetworkGate::new(
        user.normal.allowed_domains.iter().cloned().collect(),
        interactive && approval != Approval::Never,
    );
    Ok(Arc::new(gate))
}

/// 制限モードの中継の門を作る。一覧は `[restricted] allowed_domains` で、尋ねるのは対話の起動
/// （TUI と ACP の `--approval on-request`）で承認の方針が never でないときだけである
/// （設計書 03-02「Network relay」）。
fn restricted_network_gate(
    user: &UserConfig,
    interactive: bool,
    approval: Approval,
    relay_loopback_port: Option<u16>,
) -> Arc<sandbox::proxy::NetworkGate> {
    Arc::new(sandbox::proxy::NetworkGate::restricted(
        user.restricted.allowed_domains.iter().cloned().collect(),
        interactive && approval != Approval::Never,
        relay_loopback_port,
    ))
}

/// 信頼を要する置き場所のうち、前に信頼した一覧に無いものを返す。
fn added_locations(
    current: &std::collections::BTreeSet<PathBuf>,
    known: &std::collections::BTreeSet<PathBuf>,
) -> Vec<PathBuf> {
    current
        .iter()
        .filter(|location| !known.contains(*location))
        .cloned()
        .collect()
}

/// 信頼の決定を保存する。保存できなくても、その起動の答えは使う。
/// 開けなければ診断に残して、保存しない（設計書 03-01「Project trust」）。
fn trust_store(
    root: &Path,
    paths: &DataPaths,
    diagnostics: &mut Vec<String>,
) -> Option<crate::config::trust::TrustStore> {
    match crate::config::trust::TrustStore::open(paths) {
        Ok(store) => Some(store),
        Err(error) => {
            diagnostics.push(text::trust_unreadable(root, &error));
            None
        }
    }
}

/// 利用者に尋ね、答えに応じて保存し、決定と置き場所の一覧を返す。
/// 信頼しない答えと取り消しは、置き場所を空にする（設計書 03-01「Project trust」）。
fn ask_trust(
    request: &TrustRequest,
    known: std::collections::BTreeSet<PathBuf>,
    store: Option<crate::config::trust::TrustStore>,
    confirm_trust: &mut dyn FnMut(&TrustRequest) -> Option<TrustAnswer>,
    diagnostics: &mut Vec<String>,
) -> Result<crate::agent::ProjectTrust, StartupError> {
    let answer = confirm_trust(request).ok_or(StartupError::Declined)?;
    let trusted = match answer {
        TrustAnswer::Session(trusted) | TrustAnswer::Remember(trusted) => trusted,
    };
    if !trusted && !request.added.is_empty() {
        diagnostics.push(text::trust_locations_added(&request.root, &request.added));
    }
    let mut locations = if trusted { known } else { Default::default() };
    if trusted {
        // 信頼するなら、前の一覧に今の置き場所を足す。
        locations.extend(request.locations.iter().cloned());
    }
    if let TrustAnswer::Remember(trusted) = answer {
        let decision = crate::config::trust::Decision {
            trusted,
            locations: if trusted {
                locations
                    .iter()
                    .filter_map(|location| location.to_str().map(str::to_owned))
                    .collect()
            } else {
                Default::default()
            },
        };
        if let Some(store) = store
            && let Err(error) = store.set(&request.root, &decision)
        {
            diagnostics.push(text::trust_unsaved(&request.root, &error));
        }
    }
    Ok(crate::agent::ProjectTrust {
        root: request.root.clone(),
        trusted,
        locations,
    })
}

/// オプション、同じ画面の前の決定、保存した決定、利用者への確認の順で信頼を決める。
/// 前の決定を使い回す前に、そのときの置き場所の一覧と今の置き場所を照らし、増えていれば
/// 決めていないときと同じに尋ねる（設計書 03-01「Project trust」）。
pub(super) fn decide_trust(
    args: &ExecArgs,
    overrides: Option<&SessionOverrides>,
    paths: &DataPaths,
    request: &TrustRequest,
    confirm_trust: &mut dyn FnMut(&TrustRequest) -> Option<TrustAnswer>,
    diagnostics: &mut Vec<String>,
) -> Result<crate::agent::ProjectTrust, StartupError> {
    if args.trust_project {
        return Ok(crate::agent::ProjectTrust {
            root: request.root.clone(),
            trusted: true,
            locations: request.locations.clone(),
        });
    }
    let mut request = request.clone();
    if let Some(previous) = overrides
        .and_then(|fixed| fixed.project_trust.as_ref())
        .filter(|previous| previous.root == request.root)
    {
        // 信頼しない決定は、置き場所が増えても尋ね直さない。信頼する決定だけ、
        // そのときの一覧と今の置き場所を照らす。この起動だけの答え `[s]` は
        // 保存した一覧を持たないので、この一覧で照らす。
        if !previous.trusted {
            return Ok(previous.clone());
        }
        let known: std::collections::BTreeSet<PathBuf> =
            previous.locations.iter().cloned().collect();
        request.added = added_locations(&request.locations, &known);
        if request.added.is_empty() {
            return Ok(previous.clone());
        }
        let store = trust_store(&request.root, paths, diagnostics);
        return ask_trust(&request, known, store, confirm_trust, diagnostics);
    }
    let store = trust_store(&request.root, paths, diagnostics);
    let stored = match &store {
        Some(store) => store.get(&request.root).unwrap_or_else(|error| {
            diagnostics.push(text::trust_unreadable(&request.root, &error));
            None
        }),
        None => None,
    };
    // 信頼した後に増えた置き場所は、信頼を受けていないので尋ね直す。UTF-8 でない置き場所は
    // 覚えられないので、いつも増えたものとする（設計書 03-01「Project trust」）。
    let known: std::collections::BTreeSet<PathBuf> = match stored {
        Some(decision) if !decision.trusted => {
            return Ok(crate::agent::ProjectTrust {
                root: request.root.clone(),
                trusted: false,
                locations: Default::default(),
            });
        }
        Some(decision) => {
            let known = decision.locations.into_iter().map(PathBuf::from).collect();
            request.added = added_locations(&request.locations, &known);
            if request.added.is_empty() {
                return Ok(crate::agent::ProjectTrust {
                    root: request.root.clone(),
                    trusted: true,
                    locations: known,
                });
            }
            known
        }
        None => Default::default(),
    };
    ask_trust(&request, known, store, confirm_trust, diagnostics)
}

#[cfg(test)]
mod tests;

// 設定の既定値で安全の境界を変えない（設計書 03-01「Operations that change the mode」、実装プラン P4-08）。
pub(super) fn prepare_new(
    original: &ExecArgs,
    current: &crate::agent::AgentStatus,
    paths: &DataPaths,
    check_sandbox: impl FnOnce(&Path, &Path, &Path) -> Result<(), SandboxError>,
    query_launcher: QueryLauncher,
    confirm_trust: &mut dyn FnMut(&TrustRequest) -> Option<TrustAnswer>,
) -> Result<Prepared, PreparationError> {
    let mut args = original.clone();
    args.resume = None;
    args.continue_session = false;
    args.request = super::args::Request::Text(String::new());
    // 画面の途中でも、前の決定の置き場所の一覧と今の置き場所を照らし、増えていれば
    // 起動のときと同じに尋ねる（設計書 03-01「Project trust」）。
    let mut mode_change = |_: &ModeChange| false;
    let mut processor_change = |_: &ProcessorChange| false;
    prepare(
        &args,
        Some(&SessionOverrides::from(current)),
        paths,
        check_sandbox,
        query_launcher,
        StartupPrompts {
            mode_change: &mut mode_change,
            processor_change: &mut processor_change,
            trust: confirm_trust,
        },
    )
}

/// `/fork` の写し元。停止した働き手の状態と記録、選んだ時点。
pub(super) struct ForkRequest<'a> {
    pub current: &'a crate::agent::AgentStatus,
    pub session: &'a Session,
    pub target: session::ForkTarget,
}

/// UI の停止した働き手の記録を写し、安全の値を固定して再開の道へ渡す。
pub(super) fn prepare_fork(
    original: &ExecArgs,
    source: ForkRequest<'_>,
    paths: &DataPaths,
    check_sandbox: impl FnOnce(&Path, &Path, &Path) -> Result<(), SandboxError>,
    query_launcher: QueryLauncher,
    confirm_trust: &mut dyn FnMut(&TrustRequest) -> Option<TrustAnswer>,
) -> Result<(Prepared, Option<String>), PreparationError> {
    let ForkRequest {
        current,
        session: source,
        target,
    } = source;
    let session::ForkedSession {
        session: copied,
        from,
        request,
    } = source
        .fork(paths, &current.project, target)
        .map_err(|error| PreparationError {
            error: StartupError::Session(error),
            diagnostics: Vec::new(),
        })?;
    let id = copied.id().clone();
    let mut fixed = SessionOverrides::from(current);
    fixed.forked_from = Some(from);
    fixed.provider_model = Some((current.provider.clone(), current.model.clone()));
    fixed.fork_session = Some(copied);
    let mut args = original.clone();
    args.resume = Some(id.to_string());
    args.continue_session = false;
    args.request = super::args::Request::Text(String::new());
    let mut mode_change = |_: &ModeChange| false;
    let mut processor_change = |_: &ProcessorChange| false;
    prepare(
        &args,
        Some(&fixed),
        paths,
        check_sandbox,
        query_launcher,
        StartupPrompts {
            mode_change: &mut mode_change,
            processor_change: &mut processor_change,
            trust: confirm_trust,
        },
    )
    .map(|prepared| (prepared, request))
    .map_err(|mut error| {
        error.diagnostics.push(text::fork_retained(&id));
        error
    })
}
