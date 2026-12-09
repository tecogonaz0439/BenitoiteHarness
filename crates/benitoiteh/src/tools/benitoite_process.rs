//! 処理系の起動と、診断を spill に残さない出力処理（設計書 04-01）。
use super::{Invocation, ToolContext, ToolError, ToolOutput, process_output::Output, text};
use crate::benitoite::report::{EntryForm, InspectionReport};
use crate::benitoite::{
    self, Effect, RunContext,
    diagnostics::{Diagnostic, PreparedDiagnostics, push_line},
    effects,
};
use crate::safe_fs::{SafeFsError, ScopeRelPath, ScopeRoot};
use crate::sandbox::proxy::Relay;
use crate::sandbox::run::{self, Leftovers, RunEnd, RunLimits, StopSignal};
use crate::sandbox::{self, RestrictedNetwork, SandboxCommand, SandboxStdin, run::RunCommand};
use crate::session::{Session, SpillInfo};
use serde_json::Value;
use std::os::unix::process::ExitStatusExt;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

pub(super) struct ScriptRun {
    pub(super) timeout: u64,
    pub(super) reason: crate::rewind::CheckpointReason,
    pub(super) automatic: bool,
    /// 利用者がこの一回に .agents への書き込みを承認した。
    pub(super) write_agents: bool,
    /// 承認された実行か。真なら、入口の検査の後に未読の件数を照らす。
    pub(super) approved: bool,
    /// 承認した確認の単位。未読の件数の印を引く鍵。
    pub(super) key: crate::tools::ConfirmKey,
    /// 確認した入口の形。実行の直前に、実のパスの種類がこれと同じか確かめる。
    pub(super) entry_form: EntryForm,
    /// 実行の途中の確認に示すコマンド（設計書 03-03「Network confirmation」）。
    pub(super) command: String,
    /// 利用者が確認した範囲の、全対象でない原子。中継に渡す（設計書 03-02「Network relay」）。
    pub(super) named: Vec<crate::benitoite::bounds::Scope>,
}

/// 一回の起動で中継と子の準備に渡す、実行ごとの指定。
pub(super) struct RunSettings {
    /// 利用者が確認した範囲の、全対象でない原子（設計書 03-02「Network relay」）。
    pub(super) named: Vec<crate::benitoite::bounds::Scope>,
    /// 標準入力を子へ渡すか。
    pub(super) piped: bool,
    /// 一時的なスクリプトの、確認なしの狭い方針を使うか。
    pub(super) automatic: bool,
    /// 利用者がこの一回に .agents への書き込みを承認した。
    pub(super) write_agents: bool,
}

fn verify_entry_form(path: &Path, form: EntryForm) -> Result<(), ToolError> {
    let metadata = std::fs::metadata(path)
        .map_err(|_| ToolError::InvalidArguments(text::RUN_ENTRY_FORM.into()))?;
    let matches = match form {
        EntryForm::SingleFile => metadata.is_file(),
        EntryForm::Project => metadata.is_dir(),
    };
    if matches {
        Ok(())
    } else {
        Err(ToolError::InvalidArguments(text::RUN_ENTRY_FORM.into()))
    }
}

/// 実行ごとの基点。渡せなかったときに道具の結果へ示す。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Base {
    Work,
    Tmp,
}

impl Base {
    fn name(self) -> &'static str {
        match self {
            Self::Work => "--work",
            Self::Tmp => "--tmp",
        }
    }
}

// 処理系 v0.0.15 の `crates/benitoite-cli/src/cli/registration.rs` の `parse_path` と、
// `crates/benitoite-core/src/types/scope.rs` の `PathPattern::parse`・`Path::parse` の
// 受け入れ規則を写す。`--work`・`--tmp` は、UTF-8 でない値、`?`・`[`・`]`・`{`・`}`・`*`、
// 空の要素・`.`・`..`・バックスラッシュ・NUL を含む値、絶対でない値を登録できない。
fn accepted_base(path: &Path) -> bool {
    let Some(text) = path.to_str() else {
        return false;
    };
    if text.contains('?')
        || text.contains('[')
        || text.contains(']')
        || text.contains('{')
        || text.contains('}')
        || text.contains('*')
    {
        return false;
    }
    if text == "/" {
        return true;
    }
    let Some(rest) = text.strip_prefix('/') else {
        return false;
    };
    if text.contains('\0') || text.contains('\\') {
        return false;
    }
    !rest
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
}

/// 実行の前の検査の問い合わせ。基点は渡さない（処理系が受け付けない。設計書 04-01）。
pub(super) fn check_arguments(path: &Path) -> Vec<OsString> {
    vec![
        "check".into(),
        "--report=json".into(),
        path.as_os_str().to_owned(),
    ]
}

/// テストの実行の前の検査の問い合わせ。基点は渡さない（設計書 04-01）。
pub(super) fn test_check_arguments(targets: &[PathBuf]) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["test".into(), "--check".into(), "--report=json".into()];
    args.extend(targets.iter().map(|path| path.as_os_str().to_owned()));
    args
}

/// `run` の引数。基点は入口のパスより前の `=` の形で渡す（設計書 04-01「Starting the language implementation」）。
/// 中継を使うときは `--http-proxy` を `--allow-effects` の後、基点と入口の前に置く。
pub(super) fn run_arguments(
    effects: &BTreeSet<Effect>,
    http_proxy: Option<&str>,
    path: &Path,
    script_args: &[String],
    work: &Path,
    tmp: &Path,
) -> (Vec<OsString>, Vec<Base>) {
    let mut args: Vec<OsString> = vec![
        "run".into(),
        "--diagnostics=json".into(),
        format!(
            "--allow-effects={}",
            effects::names(effects, true).join(",")
        )
        .into(),
    ];
    if let Some(url) = http_proxy {
        args.push(format!("--http-proxy={url}").into());
    }
    let mut skipped = Vec::new();
    if accepted_base(work) {
        args.push(prefixed("--work=", work));
    } else {
        skipped.push(Base::Work);
    }
    if accepted_base(tmp) {
        args.push(prefixed("--tmp=", tmp));
    } else {
        skipped.push(Base::Tmp);
    }
    args.push(path.as_os_str().to_owned());
    args.extend(script_args.iter().map(OsString::from));
    (args, skipped)
}

/// 実行する `test` の引数。基点は対象のパスより前の `=` の形で渡す（設計書 04-01）。
pub(super) fn test_arguments(
    effects: &BTreeSet<Effect>,
    http_proxy: Option<&str>,
    targets: &[PathBuf],
    work: &Path,
    tmp: &Path,
) -> (Vec<OsString>, Vec<Base>) {
    let mut args: Vec<OsString> = vec![
        "test".into(),
        "--diagnostics=json".into(),
        format!(
            "--allow-effects={}",
            effects::names(effects, true).join(",")
        )
        .into(),
    ];
    if let Some(url) = http_proxy {
        args.push(format!("--http-proxy={url}").into());
    }
    let mut skipped = Vec::new();
    if accepted_base(work) {
        args.push(prefixed("--work=", work));
    } else {
        skipped.push(Base::Work);
    }
    if accepted_base(tmp) {
        args.push(prefixed("--tmp=", tmp));
    } else {
        skipped.push(Base::Tmp);
    }
    args.extend(targets.iter().map(|path| path.as_os_str().to_owned()));
    (args, skipped)
}

/// 実行ごとの一時ディレクトリ。セッションの一時ディレクトリの下に、推測できない名前で
/// 新しく作る。既にある名前は使わず、数回だけ名前を替えて試す（設計書 04-01、01-05）。
pub(super) fn create_run_directory_if_accepted(
    parent: &ScopeRoot,
) -> Result<Option<ScopeRoot>, ToolError> {
    if !accepted_base(parent.real_path()) {
        return Ok(None);
    }
    create_run_directory(parent).map(Some)
}

pub(super) fn create_run_directory(parent: &ScopeRoot) -> Result<ScopeRoot, ToolError> {
    create_run_directory_with(parent, || {
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).map_err(|_| ToolError::State)?;
        Ok(format!("run-{}", hex(&random)))
    })
}

fn create_run_directory_with(
    parent: &ScopeRoot,
    mut name: impl FnMut() -> Result<String, ToolError>,
) -> Result<ScopeRoot, ToolError> {
    for _attempt in 0..8 {
        let name = name()?;
        match create_named_directory(parent, &name) {
            Ok(directory) => return Ok(directory),
            Err(SafeFsError::AlreadyExists(_)) => {}
            Err(error) => return Err(ToolError::InvalidArguments(text::run_tmp(&error))),
        }
    }
    Err(ToolError::InvalidArguments(text::RUN_TMP.into()))
}

fn create_named_directory(parent: &ScopeRoot, name: &str) -> Result<ScopeRoot, SafeFsError> {
    let name = ScopeRelPath::new(name)?;
    parent.create_dir_root(&name)
}

fn prefixed(prefix: &str, path: &Path) -> OsString {
    let mut value = OsString::from(prefix);
    value.push(path.as_os_str());
    value
}

/// 処理系の登録の規則に合わず、渡さない基点を返す。中継の URL が決まる前に求められる。
pub(super) fn skipped_bases(work: &Path, tmp: &Path) -> Vec<Base> {
    let mut skipped = Vec::new();
    if !accepted_base(work) {
        skipped.push(Base::Work);
    }
    if !accepted_base(tmp) {
        skipped.push(Base::Tmp);
    }
    skipped
}

pub(super) fn skipped_base_line(skipped: &[Base]) -> Option<String> {
    match skipped {
        [] => None,
        [base] => Some(format!(
            "The path base {} was not registered because its path contains a character or form that benitoite does not accept. A script that needs it stops with R0302; the run may also stop before the script starts if benitoite cannot read the working directory.",
            base.name()
        )),
        bases => {
            let names: Vec<_> = bases.iter().map(|base| base.name()).collect();
            Some(format!(
                "The path bases {} were not registered because their paths contain a character or form that benitoite does not accept. Scripts that need them stop with R0302; the run may also stop before the script starts if benitoite cannot read the working directory.",
                names.join(" and ")
            ))
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut value = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        value.push_str(&format!("{byte:02x}"));
    }
    value
}

/// 道具の引数の `write_agents`。省略は偽とする（設計書 01-03「benitoite_run (restricted mode)」）。
pub(super) fn write_agents(arguments: &Value) -> bool {
    arguments
        .get("write_agents")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn failure(error: &dyn std::fmt::Display) -> ToolError {
    ToolError::InvalidArguments(text::run_failure(error))
}

use std::{
    collections::BTreeSet,
    ffi::OsString,
    io::{self, Write},
    path::{Path, PathBuf},
};
pub(super) const DIAGNOSTICS_BYTES: usize = 16 * 1024 * 1024;

pub(super) fn restricted_facts(
    context: &ToolContext,
    current: &BTreeSet<Effect>,
    previous: Option<&crate::approval::ConfirmedEffects>,
) -> Option<crate::approval::RestrictedFacts> {
    let run = context.run.as_ref()?;
    // 再検査は前の確認を含む集合で実行しうるため、今回の報告だけでは範囲が足りない
    // （設計書 04-01「Inspection report」、実装プラン P2-10）。範囲では狭めず、名前だけを使う。
    let previous = previous.map(crate::approval::ConfirmedEffects::names);
    let combined: BTreeSet<_> = current
        .iter()
        .chain(previous.iter().flatten())
        .copied()
        .collect();
    let access = effects::restricted_access(&combined, &run.processor, &run.allowed_programs);
    let mut writable = Vec::new();
    if access.write_project {
        writable.push(run.locations.project.clone());
    }
    writable.push(run.locations.temporary.clone());
    Some(crate::approval::RestrictedFacts {
        writable,
        network: access.network,
        process_run: combined.contains(&Effect::ProcessRun),
        http_connect: combined.contains(&Effect::HttpConnect),
        relay_loopback_port: run.network.loopback_port(),
        programs: access.programs,
    })
}

/// 子の環境に、今回の方針の印と、中継のときはプロキシの変数を入れる。プロキシの変数は、
/// 利用者の環境の規則を当てた後に入れるので、規則で上書きできない
/// （設計書 03-02「Changes always applied after the rules」）。`env` は起動のときに `child_environment` で
/// 作ったものなので印だけを付け直す。秘密の名前を除き直すと、利用者が通した名前まで落ちる
/// （設計書 03-02「Child process environment」）。
fn restricted_environment(
    env: std::collections::BTreeMap<OsString, OsString>,
    temporary: &Path,
    network: RestrictedNetwork,
    proxy_url: Option<&str>,
) -> std::collections::BTreeMap<OsString, OsString> {
    let mut env = crate::config::remark_child_environment(
        env,
        temporary,
        Some(("restricted", network != RestrictedNetwork::None)),
    );
    if let Some(url) = proxy_url {
        crate::sandbox::proxy::set_proxy_environment(&mut env, url);
    }
    env
}

/// 実行の権限から方針を作り、中継の方式なら中継を立てて、子に `--http-proxy` を渡せる URL を
/// 引数の組み立てへ返す。中継が立たなければ、広い側にも狭い側にも倒さず、呼ぶ側が道具の誤りに
/// する（設計書 03-02「Network relay」）。
pub(super) fn prepare(
    run: &RunContext,
    effects: &BTreeSet<Effect>,
    command: String,
    arguments: impl FnOnce(Option<&str>) -> Vec<OsString>,
    settings: RunSettings,
) -> Result<(RunCommand, Option<Relay>), crate::sandbox::SandboxError> {
    let mut access = effects::restricted_access(effects, &run.processor, &run.allowed_programs);
    access.write_agents = settings.write_agents;
    let policy = sandbox::restricted_policy(&access, &run.locations, &run.denied_candidates)?;
    let policy = if settings.automatic {
        sandbox::scratch_policy(&policy, &run.locations, &run.processor)?
    } else {
        policy
    };
    let (policy, relay, proxy_url) = match access.network {
        RestrictedNetwork::Relay => {
            let (policy, relay, url) = Relay::start(
                &run.network,
                command,
                run.locations.project.clone(),
                settings.named,
                policy,
            )?;
            (policy, Some(relay), Some(url))
        }
        RestrictedNetwork::None | RestrictedNetwork::AllIp => (policy, None, None),
    };
    let args = arguments(proxy_url.as_deref());
    let env = restricted_environment(
        run.env.clone(),
        &run.locations.temporary,
        access.network,
        proxy_url.as_deref(),
    );
    let command = SandboxCommand {
        policy,
        program: run.processor.clone(),
        args,
        cwd: run.locations.project.clone(),
        env,
        stdin: if settings.piped {
            SandboxStdin::Piped
        } else {
            SandboxStdin::Null
        },
    };
    #[cfg(target_os = "linux")]
    {
        let prepared = command.prepare_with_bubblewrap(
            &run.bubblewrap,
            &run.helper,
            &run.scratch,
            &run.placeholders,
        )?;
        let prepared = match &relay {
            Some(relay) => prepared.with_proxy(Arc::clone(&relay.run)),
            None => prepared,
        };
        Ok((prepared.into(), relay))
    }
    #[cfg(not(target_os = "linux"))]
    {
        Ok((command.to_command(&run.helper)?.into(), relay))
    }
}

pub(super) fn render(
    diagnostics: Vec<Diagnostic>,
    context: &ToolContext,
    cancelled: &std::sync::atomic::AtomicBool,
) -> String {
    let rendered =
        PreparedDiagnostics::new(diagnostics, context, cancelled).render(context, None, cancelled);
    let mut body = rendered.text;
    if rendered.unread > 0 {
        push_line(
            &mut body,
            &benitoite::text::unread_diagnostics(rendered.unread),
        );
    }
    body
}

pub(super) fn finish(
    output: &mut Output,
    session: &Session,
) -> Result<(String, Option<SpillInfo>), ToolError> {
    output.closed = true;
    let (mut body, first, total, truncated) = output.tail();
    let spill = match output.writer.take() {
        Some(writer) if truncated => writer.finish().ok(),
        Some(writer) => {
            writer
                .discard()
                .map_err(|e| ToolError::InvalidArguments(e.to_string()))?;
            None
        }
        None => None,
    };
    if truncated {
        append(
            &mut body,
            &text::bash_truncated(
                first,
                total,
                total,
                spill.as_ref().map(|s| (s, session.directory())),
            ),
        );
    }
    Ok((body, spill))
}

pub(super) fn append(body: &mut String, line: &str) {
    if line.is_empty() {
        return;
    }
    if !body.is_empty() && !body.ends_with('\n') {
        body.push('\n');
    }
    body.push_str(line);
}

// 診断を末尾の保持と分ける。診断を大量に書かれても D1 の可否判定を省略しない。
pub(super) struct Stderr {
    pub(super) other: Output,
    line: Vec<u8>,
    pub(super) diagnostics: Vec<Diagnostic>,
    diagnostic_bytes: usize,
    pub(super) effects_changed: bool,
    targets: Vec<(std::path::PathBuf, bool)>,
    pub(super) omitted: usize,
    // 省略した診断も集計を失わない。道具の終了判定には処理系の終了値を使う。
    pub(super) omitted_error: bool,
    oversized: bool,
    forwarding: bool,
    pub(super) closed: bool,
}
impl Stderr {
    pub(super) fn new(other: Output, targets: Vec<std::path::PathBuf>) -> Self {
        Self {
            other,
            line: Vec::new(),
            diagnostics: Vec::new(),
            diagnostic_bytes: 0,
            effects_changed: false,
            targets: targets
                .into_iter()
                .map(|p| {
                    let directory = p.is_dir();
                    (p, directory)
                })
                .collect(),
            omitted: 0,
            omitted_error: false,
            oversized: false,
            forwarding: false,
            closed: false,
        }
    }
    pub(super) fn end_line(&mut self) -> io::Result<()> {
        if self.oversized {
            self.omitted = self.omitted.saturating_add(1);
        } else if !self.forwarding && !self.line.is_empty() {
            match benitoite::diagnostics::parse_line(&self.line) {
                Some(d) => {
                    self.effects_changed |= d.code.as_deref() == Some("E0512")
                        && d.primary.as_ref().is_some_and(|span| {
                            self.targets.iter().any(|(path, directory)| {
                                if *directory {
                                    Path::new(&span.file).starts_with(path)
                                } else {
                                    Path::new(&span.file) == path
                                }
                            })
                        });
                    self.diagnostic_bytes = self.diagnostic_bytes.saturating_add(self.line.len());
                    if self.diagnostic_bytes <= DIAGNOSTICS_BYTES
                        && self.diagnostics.len() < benitoite::diagnostics::MAX_RESOLVED_DIAGNOSTICS
                    {
                        self.diagnostics.push(d);
                    } else {
                        self.omitted = self.omitted.saturating_add(1);
                        self.omitted_error |= d.severity == "error";
                    }
                }
                None => self.other.write_all(&self.line)?,
            }
        }
        self.line.clear();
        self.oversized = false;
        self.forwarding = false;
        Ok(())
    }
}
impl Write for Stderr {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.closed {
            return Ok(bytes.len());
        }
        for part in bytes.split_inclusive(|b| *b == b'\n') {
            if self.forwarding {
                self.other.write_all(part)?;
            } else if !self.oversized {
                if self.line.len().saturating_add(part.len()) <= DIAGNOSTICS_BYTES {
                    self.line.extend_from_slice(part);
                } else if self.line.iter().copied().find(|b| !b.is_ascii_whitespace()) == Some(b'{')
                {
                    self.line.clear();
                    self.oversized = true;
                } else {
                    self.other.write_all(&self.line)?;
                    self.line.clear();
                    self.other.write_all(part)?;
                    self.forwarding = true;
                }
            }
            if part.ends_with(b"\n") {
                self.end_line()?;
            }
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(super) fn execute_report(
    context: &ToolContext,
    arguments: &Value,
    path: &Path,
    report: InspectionReport,
    options: ScriptRun,
    invocation: &Invocation<'_>,
) -> Result<ToolOutput, ToolError> {
    let timeout = options.timeout;
    // 確認の後、処理系を起動する直前に、実のパスの種類が確認した入口の形と同じか
    // 確かめ直す。確認を待つ間にファイルとディレクトリが入れ替わっても、確認していない
    // 入口の形で実行しない（設計書 04-01「Inspection report」）。
    verify_entry_form(path, options.entry_form)?;
    // 入口の形の検査を通った後で、承認したときの未読の件数と再検査の件数を照らす。
    // 入口そのものが入れ替わったときは、上の検査が先に理由を返す。入口が元へ戻った
    // ときは、ここで未読の件数を確かめてから実行する（設計書 03-03「Confirmation in restricted mode」）。
    if options.approved {
        let current = crate::benitoite::diagnostics::unread_imports(
            &report.sources,
            context,
            invocation.cancelled,
        );
        if context.approved_unread_changed(&options.key, current)? {
            let message = if context.noninteractive {
                crate::approval::unread_imports_denied(
                    &crate::approval::ApprovalFacts {
                        targets: vec![path.to_path_buf()],
                        unread_imports: current,
                        ..Default::default()
                    },
                    context.project.real_path(),
                )
            } else {
                crate::benitoite::text::UNREAD_IMPORTS_CHANGED.to_owned()
            };
            return Err(ToolError::InvalidArguments(message));
        }
    }
    let (Some(run), Some(session)) = (&context.run, &context.session) else {
        return Err(ToolError::InvalidArguments(text::RUN_CONTEXT.into()));
    };
    // 実行ごとの一時ディレクトリは、実行の直前にセッションの一時ディレクトリの下に作る。
    // 検査の問い合わせには作らない（設計書 04-01「Starting the language implementation」、01-05）。
    let temporary = create_run_directory(&context.temporary)?;
    let script_args: Vec<String> = arguments
        .get("args")
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let skipped = skipped_bases(&run.locations.project, temporary.real_path());
    let skipped_line = skipped_base_line(&skipped);
    let input = arguments.get("stdin").and_then(Value::as_str);
    let (command, relay) = prepare(
        run,
        &report.effects,
        options.command,
        |url| {
            run_arguments(
                &report.effects,
                url,
                path,
                &script_args,
                &run.locations.project,
                temporary.real_path(),
            )
            .0
        },
        RunSettings {
            named: options.named,
            piped: input.is_some(),
            automatic: options.automatic,
            write_agents: options.write_agents,
        },
    )
    .map_err(|e| failure(&e))?;
    let stdout = Arc::new(Mutex::new(Output::new(
        session
            .spill_writer(&format!("{}-stdout", invocation.call_id))
            .map_err(|e| failure(&e))?,
        25 * 1024,
        1000,
    )));
    let stderr = Arc::new(Mutex::new(Stderr::new(
        Output::new(
            session
                .spill_writer(&format!("{}-stderr", invocation.call_id))
                .map_err(|e| failure(&e))?,
            25 * 1024,
            1000,
        ),
        vec![path.to_owned()],
    )));
    context.checkpoint_before(options.reason, None, invocation)?;
    let outcome = run::run(
        command,
        input.unwrap_or_default().as_bytes().to_vec(),
        Arc::clone(&stdout),
        Arc::clone(&stderr),
        RunLimits {
            timeout: Duration::from_secs(timeout),
            stop_signal: StopSignal::Interrupt,
            ..RunLimits::default()
        },
        invocation.cancelled,
    );
    // 出力の後始末の失敗で、起動の集計や残存プロセスでの停止を取り消さない。
    // （設計書 03-02「Child process cleanup」、07-02「Metrics」）。
    let possibly_remaining = outcome
        .as_ref()
        .is_ok_and(|outcome| outcome.leftovers == Leftovers::PossiblyRemaining);
    let result: Result<ToolOutput, ToolError> = (|| {
        let mut stdout = stdout.lock().unwrap_or_else(PoisonError::into_inner);
        let mut stderr = stderr.lock().unwrap_or_else(PoisonError::into_inner);
        stderr.end_line()?;
        stderr.closed = true;
        let (stdout_text, spill) = finish(&mut stdout, session)?;
        let (stderr_text, stderr_spill) = finish(&mut stderr.other, session)?;
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(error) => {
                return Ok(ToolOutput {
                    processor_launches: 1,
                    spill,
                    stderr_spill,
                    ..ToolOutput::error(text::run_failure(&error))
                });
            }
        };
        let code = outcome
            .status
            .code()
            .unwrap_or_else(|| 128_i32.saturating_add(outcome.status.signal().unwrap_or(0)));
        let changed = code == 2 && stderr.effects_changed;
        let mut body = String::new();
        if !stdout_text.is_empty() {
            append(&mut body, text::RUN_STDOUT);
            append(&mut body, &stdout_text);
        }
        if !stderr_text.is_empty() {
            append(&mut body, text::RUN_STDERR);
            append(&mut body, &stderr_text);
        }
        append(
            &mut body,
            &render(
                std::mem::take(&mut stderr.diagnostics),
                context,
                invocation.cancelled,
            ),
        );
        if stderr.omitted > 0 {
            append(
                &mut body,
                &text::run_diagnostics_omitted(stderr.omitted, stderr.omitted_error),
            );
        }
        if changed {
            append(&mut body, benitoite::text::EFFECTS_CHANGED);
        }
        append(&mut body, &text::bash_exit(code));
        match outcome.end {
            RunEnd::TimedOut => append(&mut body, &text::run_timed_out(timeout)),
            RunEnd::Cancelled => append(&mut body, text::RUN_CANCELLED),
            RunEnd::Exited => {}
        }
        let stop_run = if outcome.leftovers == Leftovers::PossiblyRemaining {
            append(&mut body, text::RUN_LEFTOVERS);
            Some(crate::agent::text::LEFTOVER_PROCESSES.into())
        } else {
            None
        };
        Ok(ToolOutput {
            screen: Some(text::screen_exit(code)),
            is_error: code != 0 || outcome.end != RunEnd::Exited || stop_run.is_some(),
            spill,
            stderr_spill,
            stop_run,
            processor_launches: 1,
            ..ToolOutput::success(body)
        })
    })();
    let mut output = result.unwrap_or_else(|error| {
        let mut output = ToolOutput {
            processor_launches: 1,
            ..ToolOutput::error(error.to_string())
        };
        if possibly_remaining {
            append(&mut output.text, text::RUN_LEFTOVERS);
            output.stop_run = Some(crate::agent::text::LEFTOVER_PROCESSES.into());
        }
        output
    });
    // 中継が断った宛先と理由を、推定でなく事実として返す（設計書 03-02「Network relay」）。
    // 基点を渡さなかった行と Limits の行より前に置く。
    if let Some(relay) = &relay {
        for denial in relay.run.denials() {
            append(&mut output.text, &denial);
        }
    }
    if let Some(line) = &skipped_line {
        append(&mut output.text, line);
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn strings(args: &[OsString]) -> Vec<String> {
        args.iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    fn temporary_parent() -> Result<(std::path::PathBuf, ScopeRoot), Box<dyn std::error::Error>> {
        let base = std::env::temp_dir().join(format!(
            "bh-run-tmp-{}",
            crate::session::SessionId::generate(std::time::SystemTime::now())?
        ));
        std::fs::create_dir(&base)?;
        let root = ScopeRoot::open(&base)?;
        Ok((base, root))
    }

    // 関門: 基点を入口の後ろや検査の問い合わせに付けると、処理系が使い方の誤りにするか、
    // 検査に基点が漏れる。組み立ての位置を純粋な関数で固定する。
    #[test]
    fn work_and_tmp_are_before_the_entry_and_never_in_inspection_queries() {
        let effects = BTreeSet::from([Effect::FileRead, Effect::AssertCheck]);
        let work = Path::new("/project");
        let tmp = Path::new("/temporary/run-0123");
        let (run, _) = run_arguments(
            &effects,
            None,
            Path::new("/project/main.bnt"),
            &["one".into()],
            work,
            tmp,
        );
        assert_eq!(
            strings(&run),
            [
                "run",
                "--diagnostics=json",
                "--allow-effects=Assert.Check,File.Read",
                "--work=/project",
                "--tmp=/temporary/run-0123",
                "/project/main.bnt",
                "one",
            ]
        );
        let (test, _) = test_arguments(
            &effects,
            None,
            &[PathBuf::from("/project/tests")],
            work,
            tmp,
        );
        assert_eq!(
            strings(&test),
            [
                "test",
                "--diagnostics=json",
                "--allow-effects=Assert.Check,File.Read",
                "--work=/project",
                "--tmp=/temporary/run-0123",
                "/project/tests",
            ]
        );
        for args in [
            check_arguments(Path::new("/project/main.bnt")),
            test_check_arguments(&[PathBuf::from("/project/tests")]),
        ] {
            let text = strings(&args).join(" ");
            assert!(!text.contains("--work"), "{text}");
            assert!(!text.contains("--tmp"), "{text}");
        }
    }

    // 関門: `--http-proxy` は `--allow-effects` の後、基点と入口の前に置き、実行の前の
    // 検査の問い合わせには付けない（設計書 04-01「Starting the language implementation」）。
    #[test]
    fn http_proxy_precedes_the_bases_and_the_entry_and_never_reaches_inspection_queries() {
        let effects = BTreeSet::new();
        let url = "http://benitoiteh:token@127.0.0.1:4000";
        let (run, _) = run_arguments(
            &effects,
            Some(url),
            Path::new("/project/main.bnt"),
            &["one".into()],
            Path::new("/project"),
            Path::new("/temporary/run-0123"),
        );
        assert_eq!(
            strings(&run),
            [
                "run",
                "--diagnostics=json",
                "--allow-effects=",
                "--http-proxy=http://benitoiteh:token@127.0.0.1:4000",
                "--work=/project",
                "--tmp=/temporary/run-0123",
                "/project/main.bnt",
                "one",
            ]
        );
        let (test, _) = test_arguments(
            &effects,
            Some(url),
            &[PathBuf::from("/project/tests")],
            Path::new("/project"),
            Path::new("/temporary/run-0123"),
        );
        assert_eq!(
            strings(&test),
            [
                "test",
                "--diagnostics=json",
                "--allow-effects=",
                "--http-proxy=http://benitoiteh:token@127.0.0.1:4000",
                "--work=/project",
                "--tmp=/temporary/run-0123",
                "/project/tests",
            ]
        );
        for args in [
            check_arguments(Path::new("/project/main.bnt")),
            test_check_arguments(&[PathBuf::from("/project/tests")]),
        ] {
            let text = strings(&args).join(" ");
            assert!(!text.contains("--http-proxy"), "{text}");
        }
    }

    // 関門: UTF-8 でない基点は、置き換え文字の入った別のパスに変えず、渡さない。
    #[test]
    fn non_utf8_path_bases_are_omitted_not_replaced() {
        let mut work = std::ffi::OsString::from("/project/");
        work.push(std::ffi::OsStr::from_bytes(b"work-\xff"));
        let effects = BTreeSet::new();
        let (args, skipped) = run_arguments(
            &effects,
            None,
            Path::new("/project/main.bnt"),
            &[],
            Path::new(&work),
            Path::new("/temporary/run-0123"),
        );
        let text = strings(&args).join(" ");
        assert!(!text.contains("--work"), "{text:?}");
        assert_eq!(skipped, [Base::Work]);
    }

    // 関門: 受け付ける UTF-8 の基点は、OsString のバイト列のまま渡す。
    #[test]
    fn utf8_path_bases_are_passed_as_os_string() {
        let work = Path::new("/project/名前");
        let effects = BTreeSet::new();
        let (args, skipped) = run_arguments(
            &effects,
            None,
            Path::new("/project/main.bnt"),
            &[],
            work,
            Path::new("/temporary/run-0123"),
        );
        assert!(skipped.is_empty());
        let work_arg = args.get(3).map(|arg| arg.as_bytes().to_vec());
        assert_eq!(work_arg.as_deref(), Some("--work=/project/名前".as_bytes()));
    }

    // 関門: 処理系が登録を断る文字を含む基点を、黙って別のパスに変えず、渡さない。
    #[test]
    fn bases_the_processor_rejects_are_omitted_from_the_arguments() {
        let effects = BTreeSet::new();
        let valid = Path::new("/project");
        let invalid = Path::new("/project[old]");
        let (args, skipped) = run_arguments(
            &effects,
            None,
            Path::new("/project/main.bnt"),
            &[],
            valid,
            invalid,
        );
        let text = strings(&args).join(" ");
        assert!(!text.contains("--tmp"), "{text}");
        assert!(text.contains("--work=/project"), "{text}");
        assert_eq!(skipped, [Base::Tmp]);
        let (args, skipped) = run_arguments(
            &effects,
            None,
            Path::new("/project/main.bnt"),
            &[],
            invalid,
            valid,
        );
        let text = strings(&args).join(" ");
        assert!(!text.contains("--work"), "{text}");
        assert!(text.contains("--tmp=/project"), "{text}");
        assert_eq!(skipped, [Base::Work]);
        let (args, skipped) = test_arguments(
            &effects,
            None,
            &[PathBuf::from("/project/tests")],
            invalid,
            invalid,
        );
        let text = strings(&args).join(" ");
        assert!(
            !text.contains("--work") && !text.contains("--tmp"),
            "{text}"
        );
        assert_eq!(skipped, [Base::Work, Base::Tmp]);
        let line = skipped_base_line(&skipped).unwrap_or_default();
        assert!(
            line.contains("--work") && line.contains("--tmp") && line.contains("R0302"),
            "{line}"
        );
    }

    // 関門: 処理系 v0.0.15 の登録の字句の規則を写したことを、各文字で固定する。
    #[test]
    fn accepted_bases_follow_the_processor_registration_rule() {
        for path in [
            "/project",
            "/",
            "/project/data",
            "/project/with space",
            "/project/name:with:colon",
        ] {
            assert!(accepted_base(Path::new(path)), "{path}");
        }
        for path in [
            "/project[old]",
            "/project?",
            "/project/{x}",
            "/project/*",
            "/project/\\x",
            "/project\0x",
            "/project//data",
            "/project/./data",
            "/project/../data",
            "relative",
        ] {
            assert!(!accepted_base(Path::new(path)), "{path:?}");
        }
        assert!(!accepted_base(Path::new(std::ffi::OsStr::from_bytes(
            b"/project/\xff"
        ))));
    }

    // 関門: 中継の方式の子だけにプロキシの変数を入れ、`NO_PROXY` を除き、通信できない印を
    // 付けない。通信なしでは印を付け、IP のすべてでは変数を入れない
    // （設計書 03-02「Restricted mode policy」「Changes always applied after the rules」）。
    #[test]
    fn relay_children_get_the_proxy_environment_and_no_network_disabled_marker() {
        use std::collections::BTreeMap;
        let temporary = Path::new("/temporary");
        let mut base = BTreeMap::new();
        base.insert(
            std::ffi::OsString::from("NO_PROXY"),
            std::ffi::OsString::from("localhost"),
        );
        let url = "http://benitoiteh:token@127.0.0.1:4000";
        let relay =
            restricted_environment(base.clone(), temporary, RestrictedNetwork::Relay, Some(url));
        assert!(!relay.contains_key(std::ffi::OsStr::new("BENITOITEH_SANDBOX_NETWORK_DISABLED")));
        for name in [
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "ALL_PROXY",
            "http_proxy",
            "https_proxy",
            "all_proxy",
        ] {
            assert_eq!(
                relay.get(std::ffi::OsStr::new(name)),
                Some(&std::ffi::OsString::from(url)),
                "{name}"
            );
        }
        assert!(!relay.contains_key(std::ffi::OsStr::new("NO_PROXY")));
        let all_ip =
            restricted_environment(base.clone(), temporary, RestrictedNetwork::AllIp, None);
        assert!(!all_ip.contains_key(std::ffi::OsStr::new("BENITOITEH_SANDBOX_NETWORK_DISABLED")));
        assert!(!all_ip.contains_key(std::ffi::OsStr::new("HTTP_PROXY")));
        let none = restricted_environment(base, temporary, RestrictedNetwork::None, None);
        assert_eq!(
            none.get(std::ffi::OsStr::new("BENITOITEH_SANDBOX_NETWORK_DISABLED")),
            Some(&std::ffi::OsString::from("1"))
        );
        assert!(!none.contains_key(std::ffi::OsStr::new("HTTP_PROXY")));
    }

    // 関門: 確認の後に入口の種類が変わったら、処理系を起動しない。
    #[test]
    fn entry_form_check_rejects_a_changed_kind() -> Result<(), Box<dyn std::error::Error>> {
        let (base, parent) = temporary_parent()?;
        let file = parent.real_path().join("x.bnt");
        std::fs::write(&file, "function main() -> Unit\n return ()\nend function\n")?;
        assert!(verify_entry_form(&file, EntryForm::SingleFile).is_ok());
        assert!(verify_entry_form(&file, EntryForm::Project).is_err());
        let directory = parent.real_path().join("y.bnt");
        std::fs::create_dir(&directory)?;
        assert!(verify_entry_form(&directory, EntryForm::Project).is_ok());
        assert!(verify_entry_form(&directory, EntryForm::SingleFile).is_err());
        std::fs::remove_dir_all(&base)?;
        Ok(())
    }

    // 関門: 親に書けないときに、ほかの場所へ黙って切り替えない。
    #[test]
    fn a_parent_that_cannot_be_written_is_an_error() -> Result<(), Box<dyn std::error::Error>> {
        if rustix::process::getuid().as_raw() == 0 {
            return Ok(());
        }
        let (base, parent) = temporary_parent()?;
        std::fs::set_permissions(parent.real_path(), std::fs::Permissions::from_mode(0o500))?;
        let result = create_run_directory(&parent);
        std::fs::set_permissions(parent.real_path(), std::fs::Permissions::from_mode(0o700))?;
        assert!(result.is_err());
        assert_eq!(std::fs::read_dir(parent.real_path())?.count(), 0);
        std::fs::remove_dir_all(&base)?;
        Ok(())
    }

    // 関門: 名前を 8 回作り直しても作れないときは、道具の誤りにする。
    #[test]
    fn exhausted_run_directory_names_are_an_error() -> Result<(), Box<dyn std::error::Error>> {
        let (base, parent) = temporary_parent()?;
        let fixed = create_named_directory(&parent, "run-fixed")?;
        let result = create_run_directory_with(&parent, || Ok("run-fixed".into()));
        assert!(result.is_err());
        assert_eq!(std::fs::read_dir(parent.real_path())?.count(), 1);
        assert_eq!(fixed.real_path(), parent.real_path().join("run-fixed"));
        std::fs::remove_dir_all(&base)?;
        Ok(())
    }

    // 関門: `--tmp` を受け付けない親なら、実行ごとのディレクトリを作らない。
    #[test]
    fn an_unaccepted_tmp_parent_does_not_create_a_run_directory()
    -> Result<(), Box<dyn std::error::Error>> {
        let (base, _) = temporary_parent()?;
        let parent_path = base.join("tmp[old]");
        std::fs::create_dir(&parent_path)?;
        let parent = ScopeRoot::open(&parent_path)?;
        assert!(create_run_directory_if_accepted(&parent)?.is_none());
        assert_eq!(std::fs::read_dir(&parent_path)?.count(), 0);
        std::fs::remove_dir_all(&base)?;
        Ok(())
    }

    // 関門: ディレクトリの入口の E0512 を、入口の main.bnt の診断として見つける。
    #[test]
    fn directory_targets_find_e0512_in_the_entry_main_bnt() -> Result<(), Box<dyn std::error::Error>>
    {
        let (base, parent) = temporary_parent()?;
        let directory = parent.real_path().join("project");
        std::fs::create_dir(&directory)?;
        let span = |file: &Path| {
            serde_json::json!({"file": file, "start":{"line":1,"column":1,"offset":0},
                "end":{"line":1,"column":1,"offset":0}, "label":""})
        };
        let line = |file: &Path| {
            serde_json::json!({"kind":"check","severity":"error","code":"E0512","message":"changed",
                "primary":span(file),"secondary":[],"notes":[],"helps":[]})
            .to_string()
        };
        let mut stderr = Stderr::new(Output::memory(4096, 8), vec![directory.clone()]);
        writeln!(stderr, "{}", line(&directory.join("main.bnt")))?;
        stderr.end_line()?;
        assert!(stderr.effects_changed);

        let mut sibling = Stderr::new(
            Output::memory(4096, 8),
            vec![directory.with_file_name("project-other")],
        );
        writeln!(sibling, "{}", line(&directory.join("main.bnt")))?;
        sibling.end_line()?;
        assert!(!sibling.effects_changed);

        let mut file = Stderr::new(Output::memory(4096, 8), vec![directory.join("main.bnt")]);
        writeln!(file, "{}", line(&directory.join("other.bnt")))?;
        file.end_line()?;
        assert!(!file.effects_changed);
        std::fs::remove_dir_all(&base)?;
        Ok(())
    }

    // 関門: 既にある名前・リンク・親の外を指す名前を、実行ごとの一時ディレクトリに使わない。
    #[test]
    fn run_directories_are_new_below_the_session_temporary_directory()
    -> Result<(), Box<dyn std::error::Error>> {
        let (base, parent) = temporary_parent()?;
        let first = create_run_directory(&parent)?;
        let second = create_run_directory(&parent)?;
        assert!(first.real_path().starts_with(parent.real_path()));
        assert!(second.real_path().starts_with(parent.real_path()));
        assert_ne!(first.real_path(), second.real_path());
        assert!(
            first
                .real_path()
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("run-"))
        );
        assert_eq!(std::fs::read_dir(first.real_path())?.count(), 0);

        let named = create_named_directory(&parent, "run-fixed")?;
        assert_eq!(named.real_path(), parent.real_path().join("run-fixed"));
        assert!(matches!(
            create_named_directory(&parent, "run-fixed"),
            Err(SafeFsError::AlreadyExists(_))
        ));
        let target = base.join("outside");
        std::fs::create_dir(&target)?;
        symlink(&target, parent.real_path().join("run-link"))?;
        assert!(matches!(
            create_named_directory(&parent, "run-link"),
            Err(SafeFsError::AlreadyExists(_))
        ));
        assert!(
            create_named_directory(&parent, "../escape").is_err(),
            "a name with a separator must be rejected"
        );
        std::fs::remove_dir_all(&base)?;
        Ok(())
    }
}
