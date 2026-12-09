//! `benitoite package update` の下見・確認・書き込み（設計書 01-03「benitoite_package_update (restricted mode)」、03-02）。
//! 下見は、macOS では本物の `package.bnt` を書き換えて確認の前に戻し、Linux ではセッションの
//! `sandbox/` の下の段の場所 S の写しに書かせてから S を捨てる（設計書 03-02「Linux filesystem view」）。

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use rustix::fs::{AtFlags, Mode, OFlags};
use serde_json::Value;

use super::{
    ApprovalStatus, FileVersion, Invocation, ToolContext, ToolError, ToolOutput, text, write_path,
};
use crate::approval::{ApprovalFacts, ApprovalKind, PackageUpdateFact};
use crate::benitoite::diagnostics::{self, push_line};
use crate::rewind::CheckpointReason;
use crate::safe_fs::{SafeFsError, ScopeRelPath};
use crate::sandbox::run::{self, Leftovers, RunEnd, RunLimits, StopSignal};
use crate::sandbox::{
    self, ReadAccess, RestrictedAccess, RestrictedNetwork, SandboxCommand, SandboxStdin,
};

/// 処理系の起動の時間の上限。検査の問い合わせと同じにする（設計書 04-01）。
const TIMEOUT: Duration = Duration::from_secs(30);
/// 読む `package.bnt` の上限。
const MAX_PACKAGE_BYTES: usize = 16 * 1024 * 1024;
/// 標準出力の保持の上限。超えたら出力を読めなかったものとして書かない。
const MAX_STDOUT_BYTES: usize = 256 * 1024;
const MAX_STDOUT_LINES: usize = 10_000;
/// 診断の保持の上限。検査の問い合わせと同じ 16 MiB。
const MAX_STDERR_BYTES: usize = 16 * 1024 * 1024;
const MAX_STDERR_LINES: usize = 100_000;

/// 処理系の出力の `effects:` の続きの字下げと、`components:` の続きの字下げ。
const EFFECTS_CONTINUATION: &str = "           ";
const COMPONENTS_CONTINUATION: &str = "              ";
const EFFECTS_PREFIX: &str = "  effects: ";
const COMPONENTS_PREFIX: &str = "  components: ";
const HASH_PREFIX: &str = "  hash: ";

/// 下見で、処理系にどの `package.bnt` を書かせるか（設計書 03-02「Linux filesystem view」）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PreviewShape {
    /// 本物の `package.bnt` を書き換え、ハーネスが確認の前に B0 へ戻す（macOS）。
    InPlace,
    /// セッションの `sandbox/` に置いた段の場所 S の写しに書かせる（Linux）。
    /// 本物の `package.bnt` は変えず、S を捨てる。
    Staged,
}

impl PreviewShape {
    /// 製品の経路で、この OS の見え方を選ぶ。
    pub(crate) fn for_this_os() -> Self {
        if cfg!(target_os = "linux") {
            Self::Staged
        } else {
            Self::InPlace
        }
    }
}

/// 下見で処理系を起動した結果。試験では偽の処理系が同じ形を返す。
#[derive(Clone, Debug, Default)]
pub(crate) struct PackageRun {
    /// 終了状態。合図で終わったときは 128 + 合図の番号。
    pub code: i32,
    pub timed_out: bool,
    pub cancelled: bool,
    pub leftovers: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
    /// ハーネスが起動した子の番号。子が処理系と同じ番号であることを確かめられないときは None。
    pub pid: Option<u32>,
}

/// 試験で処理系の起動を差し替える閉包。引数、作業ディレクトリ、処理系が書く `package.bnt` の
/// パスを受け取る。最後のパスは、本物を書き換える形では本物、段の場所の形では S の中である。
#[cfg(test)]
pub(crate) type PackageLauncher =
    Box<dyn FnMut(&[OsString], &Path, &Path) -> Result<PackageRun, String> + Send>;

/// 確認の後に書く候補。確認の前の内容と、処理系が書いた後の内容を保持する。
pub(crate) struct Candidate {
    before: Vec<u8>,
    after: Vec<u8>,
    stdout: String,
    alias: Option<String>,
    /// 確認の前後の結果に添える、後始末の報告（ほかの番号の一時ファイルなど）。
    notes: Vec<String>,
}

struct PackageSource {
    path: PathBuf,
    before: Vec<u8>,
    /// 写しを作るときに写す、元のファイルの許可のビット。
    mode: u32,
}

/// 処理系の出力から読んだ、更新した依存の差。
#[derive(Debug)]
struct UpdatedDependency {
    alias: String,
    package: String,
    hash_before: Option<String>,
    hash_after: String,
    effects_recorded: bool,
    effects_unchanged: bool,
    effects: Vec<String>,
    added_effects: Vec<String>,
    removed_effects: Vec<String>,
    components: Vec<String>,
}

#[derive(Debug, Default)]
struct ParsedOutput {
    updated: Vec<UpdatedDependency>,
    unchanged: Vec<String>,
    no_updates: bool,
}

/// 下見の後に必ず行う後始末の結果。
#[derive(Debug, Default)]
struct Cleanup {
    after: Option<Vec<u8>>,
    messages: Vec<String>,
    fatal: Option<String>,
    temp_left: bool,
    stop_run: Option<String>,
}

fn invalid(message: &str) -> ToolError {
    ToolError::InvalidArguments(message.into())
}

/// 処理系の `valid_alias` と同じ規則。大文字で始まる ASCII の識別子で、`Benitoite` でない。
fn valid_alias(value: &str) -> bool {
    value.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        && value != "Benitoite"
}

fn alias(arguments: &Value) -> Result<Option<String>, ToolError> {
    match arguments.get("alias") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if valid_alias(value) => Ok(Some(value.clone())),
        Some(_) => Err(invalid(text::PACKAGE_ALIAS_INVALID)),
    }
}

fn package_rel() -> Result<ScopeRelPath, ToolError> {
    ScopeRelPath::new("package.bnt").map_err(Into::into)
}

/// リンクを辿らずに開き、通常のファイルで固いリンクが一つであることを確かめて読む。
/// 読んでいる間の変更も、開いた記述子のメタデータで確かめる（設計書 01-03「Path rules for write tools」）。
fn read_package(context: &ToolContext) -> Result<(Vec<u8>, u32), ToolError> {
    let relative = package_rel()?;
    let strict = context.project.no_follow()?;
    let mut file = strict.open_read(&relative)?;
    let metadata = file.metadata()?;
    write_path::check_metadata(&metadata)?;
    let mode = metadata.permissions().mode() & 0o7777;
    let version = FileVersion::from_metadata(&metadata);
    let limit = u64::try_from(MAX_PACKAGE_BYTES)
        .map_err(|_| ToolError::State)?
        .saturating_add(1);
    let mut bytes = Vec::new();
    (&mut file).take(limit).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_PACKAGE_BYTES {
        return Err(invalid(text::PACKAGE_TOO_LARGE));
    }
    let after = file.metadata()?;
    write_path::check_metadata(&after)?;
    if FileVersion::from_metadata(&after) != version {
        return Err(ToolError::StaleRead);
    }
    Ok((bytes, mode))
}

fn package_source(context: &ToolContext) -> Result<PackageSource, ToolError> {
    match read_package(context) {
        Ok((before, mode)) => Ok(PackageSource {
            path: context.project.real_path().join("package.bnt"),
            before,
            mode,
        }),
        Err(ToolError::SafeFs(SafeFsError::NotFound(_))) => {
            Err(invalid(text::PACKAGE_MISSING_OR_MAIN))
        }
        Err(error) => Err(error),
    }
}

pub(super) fn execute(
    context: &ToolContext,
    arguments: &Value,
    approval: ApprovalStatus,
    invocation: Invocation<'_>,
) -> Result<ToolOutput, ToolError> {
    let alias = alias(arguments)?;
    // 非対話では、`package.bnt` の種類も存在も調べず、処理系も起動しない
    // （設計書 03-03「Non-interactive handling」）。
    if context.noninteractive {
        let mut output = ToolOutput::error(crate::approval::policy_denial_message(
            ApprovalKind::PackageUpdate,
        ));
        output.policy_denied = true;
        return Ok(output);
    }
    if approval == ApprovalStatus::Approved {
        let Some(candidate) = context.take_package_candidate(invocation.call_id)? else {
            return Err(invalid(text::PACKAGE_CHANGED));
        };
        return commit(context, candidate, alias.as_deref(), &invocation);
    }
    let source = package_source(context)?;
    preview(context, &source, alias.as_deref(), &invocation)
}

fn preview(
    context: &ToolContext,
    source: &PackageSource,
    alias: Option<&str>,
    invocation: &Invocation<'_>,
) -> Result<ToolOutput, ToolError> {
    let shape = context.package_preview;
    // 本物を書き換える形だけ、下見の前に巻き戻しの時点を作る。段の場所の形は本物を変えないので、
    // 下見の前の時点を作らず、読んだ版も消さない（設計書 03-02「Linux filesystem view」）。
    if shape == PreviewShape::InPlace {
        context.checkpoint_before(CheckpointReason::Write, Some(&source.path), invocation)?;
    } else if invocation.cancelled.load(Ordering::Acquire) {
        // 巻き戻しの時点を作らない形でも、取り消しの後の起動はしない。
        return Err(invalid(text::CHECKPOINT_CANCELLED));
    }
    let stage = match shape {
        PreviewShape::InPlace => None,
        PreviewShape::Staged => Some(Stage::create(context, source)?),
    };
    // 製品の経路には本物の `<根>/package.bnt` を渡す。S の中のパスに置き換えるのは、試験の閉包に
    // 渡すときだけである。方針の `replaceable_file` を S のパスにすると、根が S になって項目を
    // 重ねられず、S のパスが方針の JSON に入る（設計書 03-02「Linux filesystem view」）。
    let launched = launch(
        context,
        context.project.real_path(),
        &source.path,
        alias,
        invocation.cancelled,
        stage.as_ref(),
    );
    let (run, launch_error) = match launched {
        Ok(run) => (Some(run), None),
        Err(error) => (None, Some(error.to_string())),
    };
    let cleanup = finish_preview(
        context,
        source,
        stage,
        run.as_ref().and_then(|run| run.pid),
        run.as_ref().is_some_and(|run| run.leftovers),
    );
    let launched = run.is_some();
    if let Some(stop_run) = cleanup.stop_run.clone() {
        let mut output = preview_failure(
            compose_failure(text::PACKAGE_LEFTOVERS, &cleanup, launch_error.as_deref()),
            launched,
        );
        output.stop_run = Some(stop_run);
        return Ok(output);
    }
    if let Some(fatal) = &cleanup.fatal {
        return Ok(preview_failure(
            compose_failure(fatal, &cleanup, launch_error.as_deref()),
            launched,
        ));
    }
    if let Some(error) = launch_error {
        return Ok(preview_failure(
            compose_failure(&error, &cleanup, None),
            launched,
        ));
    }
    let Some(run) = run else {
        return Ok(preview_failure(
            compose_failure(text::PACKAGE_LAUNCH_FAILED, &cleanup, None),
            false,
        ));
    };
    if cleanup.temp_left {
        return Ok(preview_failure(
            compose_failure(text::PACKAGE_TEMP_LEFT, &cleanup, None),
            true,
        ));
    }
    if run.timed_out || run.cancelled {
        return Ok(preview_failure(
            compose_failure(
                &if run.timed_out {
                    text::package_timed_out(TIMEOUT.as_secs())
                } else {
                    text::PACKAGE_CANCELLED.into()
                },
                &cleanup,
                None,
            ),
            true,
        ));
    }
    if run.stdout_truncated {
        return Ok(preview_failure(
            compose_failure(text::PACKAGE_OUTPUT_UNREADABLE, &cleanup, None),
            true,
        ));
    }
    // bubblewrap が根の項目を重ねられなかったときは、終了状態 1 と、処理系の診断ではない標準エラーに
    // なる。処理系の診断として読まず、下見の見え方を作れなかったものとして扱う
    // （設計書 03-02「Linux filesystem view」）。
    if shape == PreviewShape::Staged && run.code == 1 && !stderr_is_diagnostics(&run.stderr) {
        return Ok(preview_failure(
            compose_failure(text::PACKAGE_VIEW_FAILED, &cleanup, None),
            true,
        ));
    }
    if run.code != 0 {
        let diagnostics = diagnostics_text(context, &run, invocation.cancelled);
        if diagnostics.main_bnt_blocked {
            return Ok(preview_failure(
                compose_failure(text::PACKAGE_MISSING_OR_MAIN, &cleanup, None),
                true,
            ));
        }
        let body = text::package_failed(run.code, &diagnostics.text);
        return Ok(preview_failure(
            compose_failure(&body, &cleanup, None),
            true,
        ));
    }
    let Some(after) = cleanup.after.as_deref() else {
        return Ok(preview_failure(
            compose_failure(text::PACKAGE_OUTPUT_UNREADABLE, &cleanup, None),
            true,
        ));
    };
    let stdout = String::from_utf8_lossy(&run.stdout).into_owned();
    let parsed = match parse_output(&run.stdout, &source.path, alias) {
        Ok(parsed) => parsed,
        Err(()) => {
            return Ok(preview_failure(
                compose_failure(text::PACKAGE_OUTPUT_UNREADABLE, &cleanup, None),
                true,
            ));
        }
    };
    let changed = after != source.before.as_slice();
    if parsed.updated.is_empty() == changed {
        return Ok(preview_failure(
            compose_failure(text::PACKAGE_OUTPUT_MISMATCH, &cleanup, None),
            true,
        ));
    }
    if parsed.updated.is_empty() {
        // 変化がないときは確認しない（設計書 03-03「Other confirmations」）。
        let mut body = stdout;
        let diagnostics = diagnostics_text(context, &run, invocation.cancelled);
        if !diagnostics.text.is_empty() {
            push_line(&mut body, &diagnostics.text);
        }
        for message in &cleanup.messages {
            push_line(&mut body, message);
        }
        return Ok(ToolOutput {
            processor_launches: 1,
            ..ToolOutput::success(body)
        });
    }
    let facts = package_facts(&parsed);
    let mut summary = crate::approval::package_update_summary(&facts);
    for message in &cleanup.messages {
        push_line(&mut summary, message);
    }
    let mut facts = facts;
    facts.path = Some(source.path.clone());
    let request_facts = facts;
    let candidate = Candidate {
        before: source.before.clone(),
        after: after.to_vec(),
        stdout,
        alias: alias.map(str::to_owned),
        notes: cleanup.messages.clone(),
    };
    context
        .package_candidates
        .lock()
        .map_err(|_| ToolError::State)?
        .insert(invocation.call_id.to_owned(), candidate);
    let mut output = ToolOutput::needs_approval(super::ApprovalRequest {
        kind: ApprovalKind::PackageUpdate,
        facts: request_facts,
        justification: None,
        summary,
    });
    output.processor_launches = 1;
    Ok(output)
}

fn package_facts(parsed: &ParsedOutput) -> ApprovalFacts {
    ApprovalFacts {
        packages: parsed
            .updated
            .iter()
            .map(|dependency| PackageUpdateFact {
                alias: dependency.alias.clone(),
                package: dependency.package.clone(),
                hash_before: dependency.hash_before.clone(),
                hash_after: dependency.hash_after.clone(),
                effects_recorded: dependency.effects_recorded,
                effects_unchanged: dependency.effects_unchanged,
                effects: dependency.effects.clone(),
                added_effects: dependency.added_effects.clone(),
                removed_effects: dependency.removed_effects.clone(),
                components: dependency.components.clone(),
            })
            .collect(),
        ..ApprovalFacts::default()
    }
}

fn commit(
    context: &ToolContext,
    candidate: Candidate,
    alias: Option<&str>,
    invocation: &Invocation<'_>,
) -> Result<ToolOutput, ToolError> {
    if candidate.alias.as_deref() != alias {
        return Err(invalid(text::PACKAGE_CHANGED));
    }
    let package_path = context.project.real_path().join("package.bnt");
    context.checkpoint_before(CheckpointReason::Write, Some(&package_path), invocation)?;
    let current = match read_package(context) {
        Ok((read, _)) => read,
        Err(ToolError::SafeFs(SafeFsError::NotFound(_))) => {
            return Err(invalid(text::PACKAGE_CHANGED));
        }
        Err(error) => return Err(error),
    };
    if current != candidate.before {
        return Err(invalid(text::PACKAGE_CHANGED));
    }
    let relative = package_rel()?;
    context.project.write(&relative, &candidate.after, false)?;
    let (written, _) = read_package(context)?;
    if written != candidate.after {
        return Err(invalid(text::PACKAGE_WRITE_MISMATCH));
    }
    context.clear_read_version(&package_path)?;
    let mut body = candidate.stdout;
    for note in &candidate.notes {
        push_line(&mut body, note);
    }
    Ok(ToolOutput::success(body))
}

/// 処理系を起動した後の失敗も、起動した回数を 1 として返す（設計書 04-01）。
fn preview_failure(body: String, launched: bool) -> ToolOutput {
    let mut output = ToolOutput::error(body);
    if launched {
        output.processor_launches = 1;
    }
    output
}

fn compose_failure(primary: &str, cleanup: &Cleanup, launch_error: Option<&str>) -> String {
    let mut body = primary.to_owned();
    if let Some(error) = launch_error {
        push_line(&mut body, error);
    }
    if let Some(fatal) = &cleanup.fatal
        && fatal != primary
    {
        push_line(&mut body, fatal);
    }
    for message in &cleanup.messages {
        push_line(&mut body, message);
    }
    body
}

/// 下見の後に必ず行う。処理系の終わり方によらず、B1 の読み取り、B0 への復帰（本物を書き換えた形だけ）、
/// 段の場所 S の削除、起動した子の一時ファイルの片付け、残ったプロセスの扱いを行う。
fn finish_preview(
    context: &ToolContext,
    source: &PackageSource,
    stage: Option<Stage>,
    pid: Option<u32>,
    leftovers: bool,
) -> Cleanup {
    let mut cleanup = match stage {
        Some(stage) => finish_preview_staged(context, source, stage),
        None => finish_preview_in_place(context, source, pid),
    };
    if leftovers {
        cleanup.stop_run = Some(crate::agent::text::LEFTOVER_PROCESSES.into());
    }
    cleanup
}

/// 本物の `package.bnt` を書き換えて下見した形の後始末。B1 を読み、今の内容が B1 のときだけ
/// B0 に戻し、起動した子の番号の一時ファイルだけを消す。
fn finish_preview_in_place(
    context: &ToolContext,
    source: &PackageSource,
    pid: Option<u32>,
) -> Cleanup {
    let mut cleanup = Cleanup::default();
    match read_package(context) {
        Ok((after, _)) => {
            cleanup.after = Some(after.clone());
            if after != source.before {
                match restore_package(context, source, &after) {
                    Ok(()) => {
                        if context.clear_read_version(&source.path).is_err() {
                            cleanup.fatal = Some(text::PACKAGE_STATE.into());
                        }
                    }
                    Err(error) => {
                        cleanup.fatal = Some(text::package_restore_failed(&error.to_string()));
                    }
                }
            }
        }
        Err(ToolError::SafeFs(SafeFsError::NotFound(_))) => {
            match restore_missing_package(context, source) {
                Ok(()) => {
                    cleanup.fatal = Some(text::PACKAGE_MISSING_AFTER.into());
                }
                Err(error) => {
                    cleanup.fatal = Some(text::package_restore_failed(&error.to_string()));
                }
            }
        }
        Err(error) => {
            cleanup.fatal = Some(text::package_after_read_failed(&error.to_string()));
        }
    }
    match pid {
        Some(pid) => {
            if let Err(error) = remove_child_temporary(context, pid) {
                cleanup.temp_left = true;
                cleanup.messages.push(error);
            }
            let child_name = format!(".package.bnt.package-{pid}");
            let names = remaining_temporary_names(context, Some(&child_name));
            if !names.is_empty() {
                cleanup.messages.push(text::package_temp_other(&names));
            }
        }
        None => {
            let names = remaining_temporary_names(context, None);
            if !names.is_empty() {
                cleanup.temp_left = true;
                cleanup
                    .messages
                    .push(text::package_temp_unconfirmed(&names));
            }
        }
    }
    cleanup
}

/// 段の場所 S に書かせた形の後始末。S の B1 をリンクを辿らずに読み、本物の `package.bnt` が
/// B0 のままであることを確かめ、S を捨てる。本物には書かず、根の一時ファイルも探さない。
fn finish_preview_staged(context: &ToolContext, source: &PackageSource, stage: Stage) -> Cleanup {
    let mut cleanup = Cleanup::default();
    match read_stage_package(&stage) {
        Ok(after) => cleanup.after = Some(after),
        Err(error) => {
            cleanup.fatal = Some(text::package_stage_read_failed(&error.to_string()));
        }
    }
    match read_package(context) {
        Ok((current, _)) if current == source.before => {}
        Ok(_) => {
            cleanup.fatal = Some(text::PACKAGE_CHANGED_DURING_PREVIEW.into());
        }
        Err(ToolError::SafeFs(SafeFsError::NotFound(_))) => {
            cleanup.fatal = Some(text::PACKAGE_CHANGED_DURING_PREVIEW.into());
        }
        Err(error) => {
            cleanup
                .fatal
                .get_or_insert_with(|| text::package_after_read_failed(&error.to_string()));
        }
    }
    if let Err(error) = stage.remove() {
        cleanup
            .messages
            .push(text::package_stage_removal_failed(&error));
    }
    cleanup
}

/// 段の場所 S。下見の間だけ、処理系が書く `package.bnt` の写しを置く。
/// 方針の JSON には入れず、親だけが持ち、bubblewrap の準備に渡す
/// （設計書 03-02「Linux filesystem view」）。
struct Stage {
    path: PathBuf,
    package: PathBuf,
    removed: bool,
}

impl Stage {
    /// セッションの `sandbox/` の下に、推測できない名前で 700 のディレクトリを作り、
    /// B0 を `create_new` で `package.bnt` として書き、元の許可のビットを写す。
    fn create(context: &ToolContext, source: &PackageSource) -> Result<Self, ToolError> {
        let run = context
            .run
            .as_ref()
            .ok_or_else(|| invalid(text::PACKAGE_CONTEXT))?;
        let scratch = fs::canonicalize(&run.scratch).map_err(ToolError::Io)?;
        let metadata = fs::symlink_metadata(&scratch).map_err(ToolError::Io)?;
        if !metadata.is_dir()
            || metadata.permissions().mode() & 0o7777 != 0o700
            || metadata.uid() != rustix::process::geteuid().as_raw()
        {
            return Err(invalid(text::PACKAGE_STAGE_CREATE_FAILED));
        }
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|error| ToolError::Io(io::Error::other(error)))?;
        let path = scratch.join(format!(
            ".benitoiteh-package-stage-{:032x}",
            u128::from_ne_bytes(random)
        ));
        fs::DirBuilder::new().mode(0o700).create(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
        let created = fs::symlink_metadata(&path)?;
        if !created.is_dir()
            || created.permissions().mode() & 0o7777 != 0o700
            || created.uid() != rustix::process::geteuid().as_raw()
        {
            let _cleanup = fs::remove_dir(&path);
            return Err(invalid(text::PACKAGE_STAGE_CREATE_FAILED));
        }
        let real = match fs::canonicalize(&path) {
            Ok(real) => real,
            Err(error) => {
                let _cleanup = fs::remove_dir(&path);
                return Err(ToolError::Io(error));
            }
        };
        let stage = Self {
            package: real.join("package.bnt"),
            path: real,
            removed: false,
        };
        if let Err(error) = stage.initialize(source) {
            let removal = stage.discard();
            let mut message = error.to_string();
            if let Err(error) = removal {
                push_line(&mut message, &text::package_stage_removal_failed(&error));
            }
            return Err(invalid(&message));
        }
        Ok(stage)
    }

    fn initialize(&self, source: &PackageSource) -> Result<(), ToolError> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(source.mode)
            .open(&self.package)?;
        file.write_all(&source.before)?;
        file.set_permissions(fs::Permissions::from_mode(source.mode))?;
        file.sync_all()?;
        drop(file);
        let metadata = fs::symlink_metadata(&self.package)?;
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || metadata.nlink() != 1
            || metadata.uid() != rustix::process::geteuid().as_raw()
        {
            return Err(invalid(&text::package_stage_read_failed(
                text::PACKAGE_STAGE_INVALID,
            )));
        }
        Ok(())
    }

    /// リンクを辿らずに、S の直下の項目と S を消す。
    fn remove(mut self) -> Result<(), String> {
        let result = self.discard();
        if result.is_ok() {
            self.removed = true;
        }
        result
    }

    fn discard(&self) -> Result<(), String> {
        // B1 を読むときと同じく、S を O_DIRECTORY|O_NOFOLLOW で開いた記述子から消す。直下の項目は
        // `unlinkat` で、リンクを辿らずに消す。bubblewrap は項目を重ねるたびに、この S の中に
        // マウントの場所（空のファイル、空のディレクトリ、リンク）を作るので、それらも消える。
        let directory = rustix::fs::open(
            &self.path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|error| io::Error::from(error).to_string())?;
        let directory = File::from(directory);
        for name in stage_entry_names(&directory, &self.path)? {
            let path = Path::new(&name);
            // 種類は、開いた S の記述子からの `statat` で、リンクを辿らずに見る。
            let is_directory = rustix::fs::statat(&directory, path, AtFlags::SYMLINK_NOFOLLOW)
                .is_ok_and(|stat| rustix::fs::FileType::from_raw_mode(stat.st_mode).is_dir());
            match rustix::fs::unlinkat(&directory, path, AtFlags::empty()) {
                Ok(()) => {}
                // 残った子がディレクトリを作れる形ではないが、試験の偽の処理系などで現れたときは、
                // 空のディレクトリだけをリンクを辿らずに消す。中身があれば消さずに報告する。
                // macOS の `unlinkat` はディレクトリに EPERM を返すので、種類は先の `statat` で見る。
                Err(error)
                    if is_directory
                        && (error == rustix::io::Errno::ISDIR
                            || error == rustix::io::Errno::PERM) =>
                {
                    rustix::fs::unlinkat(&directory, path, AtFlags::REMOVEDIR).map_err(
                        |error| format!("{}: {}", name.to_string_lossy(), io::Error::from(error)),
                    )?;
                }
                Err(error) => {
                    return Err(format!(
                        "{}: {}",
                        name.to_string_lossy(),
                        io::Error::from(error)
                    ));
                }
            }
        }
        drop(directory);
        // S の削除も、親（scratch）を O_DIRECTORY|O_NOFOLLOW で開いた記述子から、S の名前で行う。
        let parent_path = self
            .path
            .parent()
            .ok_or_else(|| text::PACKAGE_STAGE_INVALID.to_owned())?;
        let name = self
            .path
            .file_name()
            .ok_or_else(|| text::PACKAGE_STAGE_INVALID.to_owned())?;
        let parent = rustix::fs::open(
            parent_path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|error| io::Error::from(error).to_string())?;
        let parent = File::from(parent);
        rustix::fs::unlinkat(&parent, Path::new(name), AtFlags::REMOVEDIR)
            .map_err(|error| io::Error::from(error).to_string())
    }
}

/// 開いた S の直下の名前を集める。Linux は記述子から `getdents` を読む `RawDir` を使う。
/// macOS には記述子から名前を読む安全な標準の口が無いので、同じ実のディレクトリであることを
/// 確かめてからパスで読む。削除はどちらも開いた記述子への `unlinkat` で行う。
#[cfg(target_os = "linux")]
fn stage_entry_names(directory: &File, _path: &Path) -> Result<Vec<OsString>, String> {
    use std::os::unix::ffi::OsStringExt;

    let mut names = Vec::new();
    let mut buffer = [std::mem::MaybeUninit::uninit(); 8192];
    let mut entries = rustix::fs::RawDir::new(directory, &mut buffer);
    while let Some(entry) = entries.next() {
        let entry = entry.map_err(|error| io::Error::from(error).to_string())?;
        let name = entry.file_name().to_bytes();
        if name != b"." && name != b".." {
            names.push(OsString::from_vec(name.to_vec()));
        }
    }
    Ok(names)
}

#[cfg(not(target_os = "linux"))]
fn stage_entry_names(directory: &File, path: &Path) -> Result<Vec<OsString>, String> {
    // macOS には記述子から名前を読む安全な標準の口が無い。S の形は Linux の製品の経路だけで使い、
    // macOS では試験だけなので、名前はパスから読み、削除は開いた記述子への `unlinkat` で行う。
    let metadata = directory.metadata().map_err(|error| error.to_string())?;
    let current = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if !current.is_dir() || current.dev() != metadata.dev() || current.ino() != metadata.ino() {
        return Err(text::PACKAGE_STAGE_INVALID.into());
    }
    let mut names = Vec::new();
    for entry in fs::read_dir(path).map_err(|error| error.to_string())? {
        names.push(entry.map_err(|error| error.to_string())?.file_name());
    }
    Ok(names)
}

impl Drop for Stage {
    fn drop(&mut self) {
        if !self.removed {
            let _cleanup = self.discard();
        }
    }
}

/// 段の場所の `package.bnt` を、ディレクトリの記述子からリンクを辿らずに開き、通常のファイルで
/// 固いリンクが一つ、自分の所有であることを確かめて読む。
fn read_stage_package(stage: &Stage) -> Result<Vec<u8>, ToolError> {
    let directory = rustix::fs::open(
        &stage.path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|error| ToolError::Io(io::Error::from(error)))?;
    let file = rustix::fs::openat(
        &directory,
        "package.bnt",
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|error| ToolError::Io(io::Error::from(error)))?;
    let mut file = File::from(file);
    let metadata = file.metadata()?;
    if !metadata.is_file()
        || metadata.file_type().is_symlink()
        || metadata.nlink() != 1
        || metadata.uid() != rustix::process::geteuid().as_raw()
    {
        return Err(invalid(&text::package_stage_read_failed(
            text::PACKAGE_STAGE_INVALID,
        )));
    }
    let version = FileVersion::from_metadata(&metadata);
    let limit = u64::try_from(MAX_PACKAGE_BYTES)
        .map_err(|_| ToolError::State)?
        .saturating_add(1);
    let mut bytes = Vec::new();
    (&mut file).take(limit).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_PACKAGE_BYTES {
        return Err(invalid(text::PACKAGE_TOO_LARGE));
    }
    let after = file.metadata()?;
    if FileVersion::from_metadata(&after) != version
        || after.nlink() != 1
        || after.uid() != rustix::process::geteuid().as_raw()
    {
        return Err(invalid(&text::package_stage_read_failed(
            text::PACKAGE_STAGE_CHANGED,
        )));
    }
    Ok(bytes)
}

/// 標準エラーが処理系の診断（一行ずつが JSON）として読めるか。空なら読めないものとする。
fn stderr_is_diagnostics(bytes: &[u8]) -> bool {
    let mut saw = false;
    for line in bytes.split(|byte| *byte == b'\n') {
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        if serde_json::from_slice::<Value>(line).is_err() {
            return false;
        }
        saw = true;
    }
    saw
}

/// 今の内容が B1 のままのときだけ B0 に戻し、戻した内容を読み直して確かめる。
fn restore_package(
    context: &ToolContext,
    source: &PackageSource,
    after: &[u8],
) -> Result<(), ToolError> {
    let (current, _) = read_package(context)?;
    if current != after {
        return Err(invalid(text::PACKAGE_RESTORE_CHANGED));
    }
    let relative = package_rel()?;
    context.project.write(&relative, &source.before, false)?;
    let (written, _) = read_package(context)?;
    if written != source.before {
        return Err(invalid(text::PACKAGE_RESTORE_MISMATCH));
    }
    Ok(())
}

/// 下見の後に `package.bnt` が無いときは、B0 を新しく作る形で書き戻す。
fn restore_missing_package(context: &ToolContext, source: &PackageSource) -> Result<(), ToolError> {
    let relative = package_rel()?;
    context.project.write(&relative, &source.before, false)?;
    let (written, _) = read_package(context)?;
    if written != source.before {
        return Err(invalid(text::PACKAGE_RESTORE_MISMATCH));
    }
    context.clear_read_version(&source.path)?;
    Ok(())
}

/// ハーネスが起動した子の番号の一時文件だけを、通常のファイルで持ち主が自分のときに消す。
fn remove_child_temporary(context: &ToolContext, pid: u32) -> Result<(), String> {
    let name = format!(".package.bnt.package-{pid}");
    let relative = ScopeRelPath::new(&name).map_err(|error| error.to_string())?;
    match context.project.metadata(&relative) {
        Ok(metadata) => {
            if !metadata.is_file()
                || metadata.nlink() > 1
                || metadata.uid() != rustix::process::getuid().as_raw()
            {
                return Err(text::package_temp_not_removed(
                    &name,
                    text::PACKAGE_TEMP_KEPT,
                ));
            }
            context
                .project
                .remove_file(&relative)
                .map_err(|error| text::package_temp_not_removed(&name, &error.to_string()))
        }
        Err(SafeFsError::NotFound(_)) => Ok(()),
        Err(error) => Err(text::package_temp_not_removed(&name, &error.to_string())),
    }
}

/// 子の番号を確かめられないときに、残っている可能性のある名前を結果に書くために集める。
fn remaining_temporary_names(context: &ToolContext, exclude: Option<&str>) -> Vec<String> {
    let Ok(entries) = context.project.read_dir(None) else {
        return Vec::new();
    };
    entries
        .into_iter()
        .filter_map(|entry| {
            let name = entry.name.to_string_lossy().into_owned();
            let matches = name
                .strip_prefix(".package.bnt.package-")
                .is_some_and(|rest| {
                    !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit())
                });
            (matches && exclude != Some(name.as_str())).then_some(name)
        })
        .collect()
}

fn diagnostics_text(context: &ToolContext, run: &PackageRun, cancelled: &AtomicBool) -> Rendered {
    let parsed = diagnostics::parse(&run.stderr);
    let main = context.project.real_path().join("main.bnt");
    let main_display = main.to_string_lossy();
    let main_bnt_blocked = parsed.diagnostics.iter().any(|diagnostic| {
        // E0126 は primary を持たない。E0911 は入口と package.bnt の両方に書いた位置を
        // primary に持つが、断るのは main.bnt を入口にした重なりだけに限る。
        match diagnostic.code.as_deref() {
            Some("E0126") => diagnostic.message == format!("cannot write `{main_display}`"),
            Some("E0911") => ["`language`", "`dependency`"].iter().any(|what| {
                diagnostic.message
                    == format!(
                        "{what} is written both at the start of `{main_display}` and in `package.bnt`"
                    )
            }),
            _ => false,
        }
    });
    let mut text = super::benitoite_process::render(parsed.diagnostics, context, cancelled);
    for line in parsed.other_lines {
        if !line.trim().is_empty() {
            push_line(&mut text, &line);
        }
    }
    if run.stderr_truncated {
        push_line(&mut text, text::PACKAGE_DIAGNOSTICS_TRUNCATED);
    }
    Rendered {
        text,
        main_bnt_blocked,
    }
}

struct Rendered {
    text: String,
    main_bnt_blocked: bool,
}

/// 処理系の出力を、v0.0.15 の `crates/benitoite-cli/src/cli/tools/package/mod.rs` の `mod text` の形に合わせて読む。
/// 知らない行、同じ別名の二度目、別名の食い違い、制御文字、`in` のパスの食い違いを断る。
fn parse_output(stdout: &[u8], package: &Path, alias: Option<&str>) -> Result<ParsedOutput, ()> {
    let Ok(text) = std::str::from_utf8(stdout) else {
        return Err(());
    };
    let package_text = package.to_str().ok_or(())?;
    let mut parsed = ParsedOutput::default();
    let lines: Vec<&str> = text.split('\n').collect();
    for line in &lines {
        if line
            .chars()
            .any(|character| character.is_control() && character != '\t')
        {
            return Err(());
        }
    }
    let mut index = 0;
    while index < lines.len() {
        let line = lines.get(index).copied().ok_or(())?;
        if line.is_empty() {
            // 出力は改行で終わる。途中の空行は知らない行として断る。
            if index.saturating_add(1) == lines.len() {
                break;
            }
            return Err(());
        }
        if line == "no dependencies with hash to update" {
            if !parsed.updated.is_empty() || !parsed.unchanged.is_empty() {
                return Err(());
            }
            parsed.no_updates = true;
            index = index.saturating_add(1);
            continue;
        }
        let (updated, block_alias, package_name, file) = parse_block_header(line).ok_or(())?;
        if parsed.no_updates {
            return Err(());
        }
        if file.as_str() != package_text {
            return Err(());
        }
        if let Some(expected) = alias
            && block_alias != expected
        {
            return Err(());
        }
        if parsed
            .updated
            .iter()
            .any(|dependency| dependency.alias == block_alias)
            || parsed.unchanged.iter().any(|name| name == &block_alias)
        {
            return Err(());
        }
        index = index.saturating_add(1);
        if !updated {
            parsed.unchanged.push(block_alias);
            continue;
        }
        let hash_line = lines.get(index).copied().ok_or(())?;
        index = index.saturating_add(1);
        let (hash_before, hash_after) = parse_hash(hash_line)?;
        let effects_line = lines.get(index).copied().ok_or(())?;
        index = index.saturating_add(1);
        let mut effect = parse_effects(effects_line)?;
        while let Some(line) = lines.get(index).copied() {
            let Some(value) = line.strip_prefix(EFFECTS_CONTINUATION) else {
                break;
            };
            effect.record_continuation(value)?;
            index = index.saturating_add(1);
        }
        let components_line = lines.get(index).copied().ok_or(())?;
        index = index.saturating_add(1);
        let mut components = parse_components(components_line)?;
        while let Some(line) = lines.get(index).copied() {
            let Some(value) = line.strip_prefix(COMPONENTS_CONTINUATION) else {
                break;
            };
            if value.is_empty() {
                return Err(());
            }
            components.push(value.to_owned());
            index = index.saturating_add(1);
        }
        parsed.updated.push(UpdatedDependency {
            alias: block_alias,
            package: package_name,
            hash_before,
            hash_after,
            effects_recorded: effect.recorded,
            effects_unchanged: effect.unchanged,
            effects: effect.effects,
            added_effects: effect.added,
            removed_effects: effect.removed,
            components,
        });
    }
    if parsed.no_updates && (!parsed.updated.is_empty() || !parsed.unchanged.is_empty()) {
        return Err(());
    }
    if parsed.updated.is_empty() && parsed.unchanged.is_empty() && !parsed.no_updates {
        return Err(());
    }
    if alias.is_some() && parsed.updated.is_empty() && parsed.unchanged.is_empty() {
        return Err(());
    }
    Ok(parsed)
}

fn parse_block_header(line: &str) -> Option<(bool, String, String, String)> {
    let (updated, rest) = if let Some(rest) = line.strip_prefix("updated dependency ") {
        (true, rest)
    } else {
        (false, line.strip_prefix("unchanged dependency ")?)
    };
    let (alias, rest) = rest.split_once(" (package ")?;
    let (package, file) = rest.split_once(") in ")?;
    if !valid_alias(alias) || file.is_empty() {
        return None;
    }
    Some((
        updated,
        alias.to_owned(),
        package.to_owned(),
        file.to_owned(),
    ))
}

fn parse_hash(line: &str) -> Result<(Option<String>, String), ()> {
    let value = line.strip_prefix(HASH_PREFIX).ok_or(())?;
    if let Some((before, after)) = value.split_once(" -> ") {
        let before = parse_hash_value(before)?;
        let after = parse_hash_value(after)?;
        let after = after.ok_or(())?;
        Ok((before, after))
    } else {
        let after = parse_hash_value(value)?.ok_or(())?;
        Ok((Some(after.clone()), after))
    }
}

fn parse_hash_value(value: &str) -> Result<Option<String>, ()> {
    if value == "(none)" {
        return Ok(None);
    }
    let Some(hex) = value.strip_prefix("sha256:") else {
        return Err(());
    };
    if hex.len() != 64
        || !hex
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(());
    }
    Ok(Some(value.to_owned()))
}

#[derive(Debug)]
struct Effects {
    recorded: bool,
    unchanged: bool,
    effects: Vec<String>,
    added: Vec<String>,
    removed: Vec<String>,
}

impl Effects {
    fn record_continuation(&mut self, value: &str) -> Result<(), ()> {
        let (added, name) = match value.strip_prefix("+ ") {
            Some(name) => (true, name),
            None => (false, value.strip_prefix("- ").ok_or(())?),
        };
        if name.is_empty() {
            return Err(());
        }
        if added {
            self.added.push(name.to_owned());
        } else {
            self.removed.push(name.to_owned());
        }
        Ok(())
    }
}

fn parse_effects(line: &str) -> Result<Effects, ()> {
    let value = line.strip_prefix(EFFECTS_PREFIX).ok_or(())?;
    if value == "(unchanged)" {
        return Ok(Effects {
            recorded: true,
            unchanged: true,
            effects: Vec::new(),
            added: Vec::new(),
            removed: Vec::new(),
        });
    }
    if let Some(rest) = value.strip_prefix("(not recorded) -> ") {
        let effects = if rest == "(none)" {
            Vec::new()
        } else {
            rest.split(", ")
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .collect()
        };
        return Ok(Effects {
            recorded: false,
            unchanged: false,
            effects,
            added: Vec::new(),
            removed: Vec::new(),
        });
    }
    let mut effects = Effects {
        recorded: true,
        unchanged: false,
        effects: Vec::new(),
        added: Vec::new(),
        removed: Vec::new(),
    };
    effects.record_continuation(value)?;
    Ok(effects)
}

fn parse_components(line: &str) -> Result<Vec<String>, ()> {
    let value = line.strip_prefix(COMPONENTS_PREFIX).ok_or(())?;
    if value == "(none)" {
        return Ok(Vec::new());
    }
    if value.is_empty() {
        return Err(());
    }
    Ok(vec![value.to_owned()])
}

fn launch(
    context: &ToolContext,
    root: &Path,
    package: &Path,
    alias: Option<&str>,
    cancelled: &AtomicBool,
    stage: Option<&Stage>,
) -> Result<PackageRun, ToolError> {
    // 製品の経路と試験の閉包の分かれ道より前に、渡された根とファイルを確かめる。S のパスを
    // `replaceable_file` に入れる誤りを、ここで止める（設計書 03-02「Linux filesystem view」）。
    if root != context.project.real_path() || package != root.join("package.bnt") {
        return Err(invalid(text::PACKAGE_CONTEXT));
    }
    #[cfg(test)]
    {
        let mut launcher = context
            .package_launch
            .lock()
            .map_err(|_| ToolError::State)?;
        if let Some(launcher) = launcher.as_mut() {
            let mut arguments = vec![
                OsString::from("package"),
                OsString::from("update"),
                OsString::from("--diagnostics=json"),
            ];
            if let Some(alias) = alias {
                arguments.push(OsString::from(alias));
            }
            arguments.push(root.as_os_str().to_owned());
            // 試験の偽の処理系は、本物を書き換える形なら本物、段の場所の形なら S の中へ書く。
            let package_in_view = stage.map_or(package, |stage| stage.package.as_path());
            return launcher(&arguments, context.project.real_path(), package_in_view)
                .map_err(|error| invalid(&error));
        }
    }
    launch_processor(context, root, package, alias, cancelled, stage)
}

fn package_arguments(root: &Path, alias: Option<&str>) -> Vec<OsString> {
    let mut arguments = vec![
        OsString::from("package"),
        OsString::from("update"),
        OsString::from("--diagnostics=json"),
    ];
    if let Some(alias) = alias {
        arguments.push(OsString::from(alias));
    }
    arguments.push(root.as_os_str().to_owned());
    arguments
}

/// 下見の方針を作る。置き換えるファイルは、本物の `<根>/package.bnt` だけを指す。段の場所 S は
/// 方針の JSON に入れず、bubblewrap の準備にだけ渡す（設計書 03-02「Linux filesystem view」）。macOS と Linux の起動の両方が、同じ方針の作りを使う。
fn preview_policy(
    run: &crate::benitoite::RunContext,
    package: &Path,
) -> Result<sandbox::SandboxPolicy, ToolError> {
    let access = RestrictedAccess {
        write_project: false,
        network: RestrictedNetwork::None,
        programs: vec![run.processor.clone()],
        readable: ReadAccess::All,
        write_agents: false,
        replaceable_file: Some(package.to_path_buf()),
    };
    sandbox::restricted_policy(&access, &run.locations, &run.denied_candidates)
        .map_err(|error| invalid(&error.to_string()))
}

#[cfg(target_os = "macos")]
fn launch_processor(
    context: &ToolContext,
    root: &Path,
    package: &Path,
    alias: Option<&str>,
    cancelled: &AtomicBool,
    _stage: Option<&Stage>,
) -> Result<PackageRun, ToolError> {
    let run = context
        .run
        .as_ref()
        .ok_or_else(|| invalid(text::PACKAGE_CONTEXT))?;
    let policy = preview_policy(run, package)?;
    let command = SandboxCommand {
        policy,
        program: run.processor.clone(),
        args: package_arguments(root, alias),
        cwd: run.locations.project.clone(),
        env: crate::config::remark_child_environment(
            run.env.clone(),
            &run.locations.temporary,
            Some(("restricted", false)),
        ),
        stdin: SandboxStdin::Null,
    };
    let command = command
        .to_command(&run.helper)
        .map_err(|error| invalid(&error.to_string()))?;
    // 補助と sandbox-exec は exec で置き換わるので、子の番号は処理系の番号と同じになる。
    // この形を確かめられないときは、後始末で一時ファイルを消さない。
    let pid = child_is_processor(&command, &run.helper, &run.processor);
    let stdout = Arc::new(Mutex::new(super::process_output::Output::memory(
        MAX_STDOUT_BYTES,
        MAX_STDOUT_LINES,
    )));
    let stderr = Arc::new(Mutex::new(super::process_output::Output::memory(
        MAX_STDERR_BYTES,
        MAX_STDERR_LINES,
    )));
    let outcome = run::run_and_pid(
        command,
        Vec::new(),
        Arc::clone(&stdout),
        Arc::clone(&stderr),
        RunLimits {
            timeout: TIMEOUT,
            stop_signal: StopSignal::Interrupt,
            ..RunLimits::default()
        },
        cancelled,
    )
    .map_err(|error| invalid(&text::package_launch_failed(&error.to_string())))?;
    let (outcome, child) = outcome;
    let (stdout_text, _, _, stdout_truncated) =
        stdout.lock().unwrap_or_else(PoisonError::into_inner).tail();
    let (stderr_text, _, _, stderr_truncated) =
        stderr.lock().unwrap_or_else(PoisonError::into_inner).tail();
    let code = outcome
        .status
        .code()
        .unwrap_or_else(|| 128_i32.saturating_add(outcome.status.signal().unwrap_or(0)));
    Ok(PackageRun {
        code,
        timed_out: outcome.end == RunEnd::TimedOut,
        cancelled: outcome.end == RunEnd::Cancelled,
        leftovers: outcome.leftovers == Leftovers::PossiblyRemaining,
        stdout: stdout_text.into_bytes(),
        stderr: stderr_text.into_bytes(),
        stdout_truncated,
        stderr_truncated,
        pid: pid.then_some(child),
    })
}

#[cfg(target_os = "linux")]
fn launch_processor(
    context: &ToolContext,
    root: &Path,
    package: &Path,
    alias: Option<&str>,
    cancelled: &AtomicBool,
    stage: Option<&Stage>,
) -> Result<PackageRun, ToolError> {
    let run = context
        .run
        .as_ref()
        .ok_or_else(|| invalid(text::PACKAGE_CONTEXT))?;
    let stage = stage.ok_or_else(|| invalid(text::PACKAGE_CONTEXT))?;
    // 方針の JSON には S を入れず、本物の `<根>/package.bnt` を入れる。子の中では、そのパスが
    // S の写しを指す（設計書 03-02「Linux filesystem view」）。
    let policy = preview_policy(run, package)?;
    let command = SandboxCommand {
        policy,
        program: run.processor.clone(),
        args: package_arguments(root, alias),
        cwd: run.locations.project.clone(),
        env: crate::config::remark_child_environment(
            run.env.clone(),
            &run.locations.temporary,
            Some(("restricted", false)),
        ),
        stdin: SandboxStdin::Null,
    };
    let prepared = command
        .prepare_with_bubblewrap_and_stage(
            &run.bubblewrap,
            &run.helper,
            &run.scratch,
            &run.placeholders,
            Some(&stage.path),
        )
        .map_err(|error| invalid(&error.to_string()))?;
    let stdout = Arc::new(Mutex::new(super::process_output::Output::memory(
        MAX_STDOUT_BYTES,
        MAX_STDOUT_LINES,
    )));
    let stderr = Arc::new(Mutex::new(super::process_output::Output::memory(
        MAX_STDERR_BYTES,
        MAX_STDERR_LINES,
    )));
    let outcome = run::run(
        prepared,
        Vec::new(),
        Arc::clone(&stdout),
        Arc::clone(&stderr),
        RunLimits {
            timeout: TIMEOUT,
            stop_signal: StopSignal::Interrupt,
            ..RunLimits::default()
        },
        cancelled,
    )
    .map_err(|error| invalid(&text::package_launch_failed(&error.to_string())))?;
    let (stdout_text, _, _, stdout_truncated) =
        stdout.lock().unwrap_or_else(PoisonError::into_inner).tail();
    let (stderr_text, _, _, stderr_truncated) =
        stderr.lock().unwrap_or_else(PoisonError::into_inner).tail();
    let code = outcome
        .status
        .code()
        .unwrap_or_else(|| 128_i32.saturating_add(outcome.status.signal().unwrap_or(0)));
    // 処理系は bubblewrap の名前空間の孫であり、親が得る番号と同じとみなせない。S は丸ごと
    // 捨てるので、子の番号に頼る後始末は要らない。
    Ok(PackageRun {
        code,
        timed_out: outcome.end == RunEnd::TimedOut,
        cancelled: outcome.end == RunEnd::Cancelled,
        leftovers: outcome.leftovers == Leftovers::PossiblyRemaining,
        stdout: stdout_text.into_bytes(),
        stderr: stderr_text.into_bytes(),
        stdout_truncated,
        stderr_truncated,
        pid: None,
    })
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn launch_processor(
    _context: &ToolContext,
    _root: &Path,
    _package: &Path,
    _alias: Option<&str>,
    _cancelled: &AtomicBool,
    _stage: Option<&Stage>,
) -> Result<PackageRun, ToolError> {
    Err(invalid(text::PACKAGE_CONTEXT))
}

/// 起動する `Command` が、補助の `__session` から `sandbox-exec` を経て処理系を exec する形か。
/// 途中で fork する形なら、子の番号を処理系の番号と同じとみなさない。
#[cfg(target_os = "macos")]
fn child_is_processor(command: &std::process::Command, helper: &Path, processor: &Path) -> bool {
    use std::ffi::OsStr;
    if command.get_program() != helper.as_os_str() {
        return false;
    }
    let arguments: Vec<&OsStr> = command.get_args().collect();
    if arguments.first().copied() != Some(OsStr::new("__session")) {
        return false;
    }
    let Some(session_separator) = arguments
        .iter()
        .position(|argument| *argument == OsStr::new("--"))
    else {
        return false;
    };
    if arguments.get(session_separator.saturating_add(1)).copied()
        != Some(OsStr::new("/usr/bin/sandbox-exec"))
    {
        return false;
    }
    let wrapped = session_separator.saturating_add(2);
    arguments
        .get(wrapped..)
        .unwrap_or_default()
        .windows(2)
        .any(|pair| {
            pair.first().copied() == Some(OsStr::new("--"))
                && pair.get(1).copied() == Some(processor.as_os_str())
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Mode;
    use crate::config::paths::DataPaths;
    use crate::safe_fs::ScopeRoot;
    use crate::session::{Session, SessionId};
    use serde_json::json;
    use std::collections::{BTreeMap, BTreeSet};
    use std::error::Error;
    use std::fs;
    use std::os::unix::fs::{MetadataExt, symlink};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::SystemTime;

    const BEFORE: &str = "language \"0.0.15\"\n\nimport Text.Value\n";
    const AFTER: &str = "language \"0.0.15\"\ndependency Text\n  path \"deps/words\"\n  hash sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n  effects \"File.Read\"\nend dependency\n\nimport Text.Value\n";

    struct Fixture {
        root: PathBuf,
    }

    impl Fixture {
        fn new() -> Result<Self, Box<dyn Error>> {
            let root = std::env::temp_dir().join(format!(
                "bh-package-{}",
                SessionId::generate(SystemTime::now())?
            ));
            fs::create_dir(&root)?;
            let root = fs::canonicalize(root)?;
            fs::create_dir(root.join("project"))?;
            fs::create_dir(root.join("temporary"))?;
            fs::create_dir(root.join("spill"))?;
            fs::create_dir_all(root.join("config/benitoiteh"))?;
            fs::create_dir_all(root.join("state/benitoiteh"))?;
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(root.join("state/sessions/session/sandbox"))?;
            fs::create_dir(root.join("placeholders"))?;
            fs::create_dir(root.join("tmp"))?;
            fs::write(root.join("project/package.bnt"), BEFORE)?;
            Ok(Self { root })
        }

        fn project(&self) -> PathBuf {
            self.root.join("project")
        }

        fn package(&self) -> PathBuf {
            self.project().join("package.bnt")
        }

        fn paths(&self) -> Result<DataPaths, Box<dyn Error>> {
            Ok(DataPaths::from_values(
                Some(&self.root),
                Some(&self.root.join("config")),
                Some(&self.root.join("state")),
                Some(&self.root.join("tmp")),
            )?)
        }

        fn context(&self) -> Result<ToolContext, Box<dyn Error>> {
            let paths = self.paths()?;
            let project = ScopeRoot::open(self.project())?;
            let temporary = ScopeRoot::open(self.root.join("temporary"))?;
            let spill = ScopeRoot::open(self.root.join("spill"))?;
            let exclude = crate::tools::exclude::ExcludeRules::new(
                project.real_path(),
                &paths,
                spill.real_path(),
                &Default::default(),
                &Default::default(),
            )?;
            let scratch = fs::canonicalize(self.root.join("state/sessions/session/sandbox"))?;
            let run = crate::benitoite::RunContext {
                scratch_auto_effects: BTreeSet::new(),
                test_timeout: Duration::from_secs(1),
                processor: fs::canonicalize("/bin/sh")?,
                helper: PathBuf::from("/nonexistent/benitoiteh"),
                bubblewrap: PathBuf::from("/nonexistent/bwrap"),
                scratch,
                placeholders: fs::canonicalize(self.root.join("placeholders"))?,
                env: BTreeMap::new(),
                locations: crate::config::writable::WritableLocations {
                    project: project.real_path().to_path_buf(),
                    temporary: temporary.real_path().to_path_buf(),
                    additional: Vec::new(),
                },
                denied_candidates: vec![fs::canonicalize(self.root.join("state"))?],
                allowed_programs: Vec::new(),
                network: std::sync::Arc::new(crate::sandbox::proxy::NetworkGate::restricted(
                    Default::default(),
                    false,
                    None,
                )),
            };
            Ok(
                ToolContext::new(Mode::Restricted, project, temporary, spill, exclude)
                    .with_run_context(run),
            )
        }

        fn scratch(&self) -> PathBuf {
            self.root.join("state/sessions/session/sandbox")
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _removed = fs::remove_dir_all(&self.root);
        }
    }

    fn output(root: &Path) -> String {
        format!(
            "updated dependency Text (package Words) in {}\n  hash: (none) -> sha256:{}\n  effects: (not recorded) -> File.Read\n  components: (none)\n",
            root.join("package.bnt").display(),
            "a".repeat(64)
        )
    }

    fn invocation<'a>(
        cancelled: &'a AtomicBool,
        confirmed: &'a BTreeMap<crate::tools::ConfirmKey, crate::approval::ConfirmedEffects>,
        domains: &'a BTreeSet<String>,
    ) -> Invocation<'a> {
        Invocation {
            call_id: "call",
            cancelled,
            confirmed_effects: confirmed,
            call_approved_effects: None,
            session_domains: domains,
        }
    }

    fn launcher(
        context: &ToolContext,
        writes: bool,
        run: PackageRun,
    ) -> Result<(), Box<dyn Error>> {
        let root = context.project.real_path().to_path_buf();
        let after = AFTER.to_owned();
        let stdout = output(&root).into_bytes();
        *context.package_launch.lock().map_err(|_| "poisoned")? = Some(Box::new(
            move |_arguments: &[OsString],
                  cwd: &Path,
                  package: &Path|
                  -> Result<PackageRun, String> {
                if cwd != root {
                    return Err("wrong working directory".into());
                }
                if writes {
                    fs::write(package, &after).map_err(|error| error.to_string())?;
                }
                Ok(PackageRun {
                    stdout: stdout.clone(),
                    ..run.clone()
                })
            },
        ));
        Ok(())
    }

    fn run_status(mut run: PackageRun) -> PackageRun {
        run.pid = Some(12345);
        run
    }

    #[test]
    fn alias_follows_the_processor_rule() {
        for alias in ["Text", "A", "A_1", "Z9"] {
            assert!(valid_alias(alias), "{alias}");
        }
        for alias in ["", "text", "Benitoite", "1Text", "Text-1", "Text\n"] {
            assert!(!valid_alias(alias), "{alias:?}");
        }
        assert_eq!(alias(&json!({})).ok().flatten(), None);
        assert_eq!(
            alias(&json!({"alias":"Text"})).ok().flatten(),
            Some("Text".into())
        );
        assert!(alias(&json!({"alias":"text"})).is_err());
    }

    // 関門: 非対話では package.bnt の種類も存在も調べず、処理系を起動しない。
    #[test]
    fn noninteractive_refusal_precedes_the_file_and_the_processor() -> Result<(), Box<dyn Error>> {
        let fixture = Fixture::new()?;
        let mut context = fixture.context()?;
        context.noninteractive = true;
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        *context.package_launch.lock().map_err(|_| "poisoned")? =
            Some(Box::new(move |_arguments, _cwd, _package| {
                counter.fetch_add(1, Ordering::Relaxed);
                Ok(PackageRun::default())
            }));
        let before = fs::metadata(fixture.package())?;
        let cancelled = AtomicBool::new(false);
        let confirmed = BTreeMap::new();
        let domains = BTreeSet::new();
        let result = execute(
            &context,
            &json!({}),
            ApprovalStatus::Unapproved,
            invocation(&cancelled, &confirmed, &domains),
        )?;
        assert!(result.is_error);
        assert!(result.policy_denied);
        assert_eq!(
            result.text,
            crate::approval::policy_denial_message(ApprovalKind::PackageUpdate)
        );
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        let after = fs::metadata(fixture.package())?;
        assert_eq!(before.ino(), after.ino());
        assert_eq!(fs::read(fixture.package())?, BEFORE.as_bytes());
        Ok(())
    }

    // 関門: 下見は確認を求め、B0 に戻る。許された後の二度目の呼び出しだけが B1 を書く。
    #[test]
    fn preview_restores_before_and_approved_call_writes_after() -> Result<(), Box<dyn Error>> {
        let fixture = Fixture::new()?;
        let context = fixture.context()?;
        launcher(&context, true, run_status(PackageRun::default()))?;
        let cancelled = AtomicBool::new(false);
        let confirmed = BTreeMap::new();
        let domains = BTreeSet::new();
        let first = execute(
            &context,
            &json!({}),
            ApprovalStatus::Unapproved,
            invocation(&cancelled, &confirmed, &domains),
        )?;
        assert!(!first.is_error, "{}", first.text);
        assert_eq!(first.processor_launches, 1);
        let request = first.approval.ok_or("missing approval")?;
        assert_eq!(request.kind, ApprovalKind::PackageUpdate);
        assert_eq!(request.facts.packages.len(), 1);
        let package = request.facts.packages.first().ok_or("missing package")?;
        assert_eq!(package.alias, "Text");
        assert_eq!(package.package, "Words");
        assert_eq!(package.hash_before, None);
        assert_eq!(package.hash_after, format!("sha256:{}", "a".repeat(64)));
        assert!(!package.effects_recorded);
        assert_eq!(package.effects, ["File.Read"]);
        assert_eq!(fs::read(fixture.package())?, BEFORE.as_bytes());

        let second = execute(
            &context,
            &json!({}),
            ApprovalStatus::Approved,
            invocation(&cancelled, &confirmed, &domains),
        )?;
        assert!(!second.is_error, "{}", second.text);
        assert_eq!(fs::read(fixture.package())?, AFTER.as_bytes());
        assert!(
            context
                .package_candidates
                .lock()
                .map_err(|_| "poisoned")?
                .is_empty()
        );
        Ok(())
    }

    // 関門: 確認の後に B0 が変わったら、許されていても書かない。
    #[test]
    fn commit_refuses_when_the_file_changed_after_the_preview() -> Result<(), Box<dyn Error>> {
        let fixture = Fixture::new()?;
        let context = fixture.context()?;
        launcher(&context, true, run_status(PackageRun::default()))?;
        let cancelled = AtomicBool::new(false);
        let confirmed = BTreeMap::new();
        let domains = BTreeSet::new();
        let _first = execute(
            &context,
            &json!({}),
            ApprovalStatus::Unapproved,
            invocation(&cancelled, &confirmed, &domains),
        )?;
        fs::write(fixture.package(), "changed\n")?;
        let second = execute(
            &context,
            &json!({}),
            ApprovalStatus::Approved,
            invocation(&cancelled, &confirmed, &domains),
        );
        assert_eq!(
            second
                .err()
                .map(|error| error.to_string())
                .unwrap_or_default(),
            text::PACKAGE_CHANGED
        );
        assert_eq!(fs::read_to_string(fixture.package())?, "changed\n");
        Ok(())
    }

    // 関門: 再開で候補が失われた後の二度目の呼び出しは、書かずに誤りにする。
    #[test]
    fn approved_call_without_a_candidate_is_an_error() -> Result<(), Box<dyn Error>> {
        let fixture = Fixture::new()?;
        let context = fixture.context()?;
        let cancelled = AtomicBool::new(false);
        let confirmed = BTreeMap::new();
        let domains = BTreeSet::new();
        let result = execute(
            &context,
            &json!({}),
            ApprovalStatus::Approved,
            invocation(&cancelled, &confirmed, &domains),
        );
        assert!(result.is_err());
        assert_eq!(fs::read(fixture.package())?, BEFORE.as_bytes());
        Ok(())
    }

    #[test]
    fn discarding_the_candidate_removes_the_second_call() -> Result<(), Box<dyn Error>> {
        let fixture = Fixture::new()?;
        let context = fixture.context()?;
        launcher(&context, true, run_status(PackageRun::default()))?;
        let cancelled = AtomicBool::new(false);
        let confirmed = BTreeMap::new();
        let domains = BTreeSet::new();
        let _first = execute(
            &context,
            &json!({}),
            ApprovalStatus::Unapproved,
            invocation(&cancelled, &confirmed, &domains),
        )?;
        context.discard_package_candidate("call")?;
        let second = execute(
            &context,
            &json!({}),
            ApprovalStatus::Approved,
            invocation(&cancelled, &confirmed, &domains),
        );
        assert!(second.is_err());
        assert_eq!(fs::read(fixture.package())?, BEFORE.as_bytes());
        Ok(())
    }

    // 関門: 時間切れでも B0 に戻し、起動した子の番号の一時ファイルだけを消す。
    #[test]
    fn timeout_restores_before_and_removes_the_child_temporary() -> Result<(), Box<dyn Error>> {
        let fixture = Fixture::new()?;
        let context = fixture.context()?;
        let pid = 424_242_u32;
        let root = context.project.real_path().to_path_buf();
        let after = AFTER.to_owned();
        let stdout = output(&root).into_bytes();
        *context.package_launch.lock().map_err(|_| "poisoned")? = Some(Box::new(
            move |_arguments: &[OsString],
                  _cwd: &Path,
                  package: &Path|
                  -> Result<PackageRun, String> {
                fs::write(package, &after).map_err(|error| error.to_string())?;
                fs::write(
                    package.with_file_name(format!(".package.bnt.package-{pid}")),
                    "temporary\n",
                )
                .map_err(|error| error.to_string())?;
                Ok(PackageRun {
                    timed_out: true,
                    stdout: stdout.clone(),
                    pid: Some(pid),
                    ..PackageRun::default()
                })
            },
        ));
        let cancelled = AtomicBool::new(false);
        let confirmed = BTreeMap::new();
        let domains = BTreeSet::new();
        let result = execute(
            &context,
            &json!({}),
            ApprovalStatus::Unapproved,
            invocation(&cancelled, &confirmed, &domains),
        )?;
        assert!(result.is_error);
        assert_eq!(result.processor_launches, 1);
        assert!(result.approval.is_none());
        assert_eq!(fs::read(fixture.package())?, BEFORE.as_bytes());
        assert!(
            !fixture
                .project()
                .join(format!(".package.bnt.package-{pid}"))
                .exists()
        );
        Ok(())
    }

    #[test]
    fn cleanup_removes_only_the_child_number() -> Result<(), Box<dyn Error>> {
        let fixture = Fixture::new()?;
        let context = fixture.context()?;
        let child = fixture.project().join(".package.bnt.package-111");
        let other = fixture.project().join(".package.bnt.package-222");
        fs::write(&child, "child")?;
        fs::write(&other, "other")?;
        remove_child_temporary(&context, 111)
            .map_err(|error| -> Box<dyn Error> { error.into() })?;
        assert!(!child.exists());
        assert!(other.exists());
        // 名前の形では探さない。別の番号は、その番号で呼ばない限り消さない。
        remove_child_temporary(&context, 333)
            .map_err(|error| -> Box<dyn Error> { error.into() })?;
        assert!(other.exists());
        Ok(())
    }

    #[test]
    fn missing_symlink_and_hard_link_are_refused_before_the_processor() -> Result<(), Box<dyn Error>>
    {
        for kind in ["missing", "symlink", "hardlink"] {
            let fixture = Fixture::new()?;
            let context = fixture.context()?;
            match kind {
                "missing" => fs::remove_file(fixture.package())?,
                "symlink" => {
                    let target = fixture.root.join("target.bnt");
                    fs::write(&target, BEFORE)?;
                    fs::remove_file(fixture.package())?;
                    symlink(&target, fixture.package())?;
                }
                "hardlink" => {
                    fs::hard_link(fixture.package(), fixture.root.join("hard.bnt"))?;
                }
                _ => return Err("unknown kind".into()),
            }
            let calls = Arc::new(AtomicUsize::new(0));
            let counter = Arc::clone(&calls);
            *context.package_launch.lock().map_err(|_| "poisoned")? =
                Some(Box::new(move |_arguments, _cwd, _package| {
                    counter.fetch_add(1, Ordering::Relaxed);
                    Ok(PackageRun::default())
                }));
            let cancelled = AtomicBool::new(false);
            let confirmed = BTreeMap::new();
            let domains = BTreeSet::new();
            let result = execute(
                &context,
                &json!({}),
                ApprovalStatus::Unapproved,
                invocation(&cancelled, &confirmed, &domains),
            );
            let message = result
                .err()
                .map(|error| error.to_string())
                .unwrap_or_default();
            assert!(!message.is_empty(), "{kind}");
            if kind == "missing" {
                assert_eq!(message, text::PACKAGE_MISSING_OR_MAIN, "{kind}");
            }
            assert_eq!(calls.load(Ordering::Relaxed), 0, "{kind}");
        }
        Ok(())
    }

    fn package_output() -> String {
        format!(
            "updated dependency Text (package Words) in /p/package.bnt\n  hash: (none) -> sha256:{}\n  effects: (not recorded) -> File.Read\n  components: (none)\n",
            "a".repeat(64)
        )
    }

    #[test]
    fn output_reader_accepts_each_v0_0_14_shape() -> Result<(), Box<dyn Error>> {
        let package = Path::new("/p/package.bnt");
        let parsed = parse_output(package_output().as_bytes(), package, Some("Text"))
            .map_err(|()| "updated")?;
        assert_eq!(parsed.updated.len(), 1);
        let dependency = parsed.updated.first().ok_or("missing updated")?;
        assert_eq!(dependency.hash_before, None);
        assert!(!dependency.effects_recorded);

        let unchanged = "unchanged dependency Text (package Words) in /p/package.bnt\n";
        let parsed = parse_output(unchanged.as_bytes(), package, None).map_err(|()| "unchanged")?;
        assert_eq!(parsed.unchanged, ["Text"]);
        assert!(parsed.updated.is_empty());

        let no_updates = "no dependencies with hash to update\n";
        let parsed = parse_output(no_updates.as_bytes(), package, None).map_err(|()| "none")?;
        assert!(parsed.no_updates);

        let hash_same = format!(
            "updated dependency Text (package Words) in /p/package.bnt\n  hash: sha256:{}\n  effects: (unchanged)\n  components: one.wasm (no imports)\n              two.wasm: bad\n",
            "b".repeat(64)
        );
        let parsed = parse_output(hash_same.as_bytes(), package, None).map_err(|()| "same hash")?;
        let dependency = parsed.updated.first().ok_or("missing updated")?;
        assert_eq!(dependency.hash_before, dependency.hash_after.clone().into());
        assert!(dependency.effects_unchanged);
        assert_eq!(dependency.components.len(), 2);

        let multiple = [
            package_output(),
            "unchanged dependency Other (package Other) in /p/package.bnt\n".into(),
            package_output().replace("Text", "Third"),
        ]
        .concat();
        let parsed = parse_output(multiple.as_bytes(), package, None).map_err(|()| "multiple")?;
        assert_eq!(parsed.updated.len(), 2);
        assert_eq!(parsed.unchanged, ["Other"]);
        Ok(())
    }

    #[test]
    fn output_reader_refuses_unknown_duplicate_mismatch_control_and_file() {
        let package = Path::new("/p/package.bnt");
        for (text, alias) in [
            (format!("{}unknown line\n", package_output()), Some("Text")),
            (package_output().replace("Text", "Other"), Some("Text")),
            (
                format!(
                    "{}updated dependency Text (package Words) in /p/package.bnt\n",
                    package_output()
                ),
                None,
            ),
            (
                package_output().replace("File.Read", "File.Read\u{7}"),
                Some("Text"),
            ),
            (
                package_output().replace("/p/package.bnt", "/p/other.bnt"),
                Some("Text"),
            ),
            (
                package_output().replace("(not recorded) -> File.Read", "(bogus)"),
                Some("Text"),
            ),
        ] {
            assert!(
                parse_output(text.as_bytes(), package, alias).is_err(),
                "{text:?}"
            );
        }
        assert!(parse_output(b"", package, None).is_err());
        assert!(parse_output(b"no dependencies with hash to update", package, None).is_ok());
    }

    // 関門: 出力が updated なのに B1 = B0、または unchanged なのに B1 != B0 なら書かない。
    #[test]
    fn output_and_written_content_must_agree() -> Result<(), Box<dyn Error>> {
        for writes in [false, true] {
            let fixture = Fixture::new()?;
            let context = fixture.context()?;
            let root = context.project.real_path().to_path_buf();
            let stdout = if writes {
                "unchanged dependency Text (package Words) in /p/package.bnt\n"
                    .replace("/p", &root.display().to_string())
                    .into_bytes()
            } else {
                output(&root).into_bytes()
            };
            let after = AFTER.to_owned();
            *context.package_launch.lock().map_err(|_| "poisoned")? = Some(Box::new(
                move |_arguments: &[OsString],
                      _cwd: &Path,
                      package: &Path|
                      -> Result<PackageRun, String> {
                    if writes {
                        fs::write(package, &after).map_err(|error| error.to_string())?;
                    }
                    Ok(PackageRun {
                        stdout: stdout.clone(),
                        pid: Some(12345),
                        ..PackageRun::default()
                    })
                },
            ));
            let cancelled = AtomicBool::new(false);
            let confirmed = BTreeMap::new();
            let domains = BTreeSet::new();
            let result = execute(
                &context,
                &json!({}),
                ApprovalStatus::Unapproved,
                invocation(&cancelled, &confirmed, &domains),
            )?;
            assert!(result.is_error, "writes={writes}");
            assert_eq!(result.processor_launches, 1, "writes={writes}");
            assert!(result.approval.is_none(), "writes={writes}");
            assert_eq!(fs::read(fixture.package())?, BEFORE.as_bytes());
        }
        Ok(())
    }

    // 関門: 下見の前と書き込みの前に巻き戻しの時点を作り、書いた後の版を消す。
    #[test]
    fn preview_and_commit_create_rewind_points() -> Result<(), Box<dyn Error>> {
        let fixture = Fixture::new()?;
        let paths = fixture.paths()?;
        let session = Session::create(&paths, SessionId::generate(SystemTime::now())?)?;
        session
            .writer()?
            .append(&crate::session::Record::Header(crate::session::Header {
                forked_from: None,
                format: crate::session::FORMAT_VERSION,
                session_id: session.id().to_string(),
                started_at: session.id().started_at_utc(),
                benitoiteh_version: "test".into(),
                mode: crate::session::RecordedMode::Restricted,
                project_dir: fixture.project(),
                provider: crate::session::RecordedProvider {
                    name: "mock".into(),
                    base_url: "http://localhost".into(),
                    model: "model".into(),
                    adapter: crate::provider::AdapterKind::OpenAiChat,
                },
                benitoite: None,
                system_prompt_sha256: "test".into(),
                tools_sha256: "test".into(),
                completion_check: None,
                compaction: None,
                after_write_check: None,
                read_line_numbers: None,
                multiple_edits: None,
                nested_instructions: None,
                plan_tool: None,
                plugins: Vec::new(),
                skills: Vec::new(),
            }))?;
        let mut context = fixture.context()?;
        let recorder = crate::rewind::CheckpointRecorder::new(
            session.clone(),
            &context.project,
            context.exclude.clone(),
            &[],
        )
        .map_err(|error| -> Box<dyn Error> { error.to_string().into() })?;
        context.checkpoints = Some(recorder);
        context.session = Some(session.clone());
        launcher(&context, true, run_status(PackageRun::default()))?;
        let cancelled = AtomicBool::new(false);
        let confirmed = BTreeMap::new();
        let domains = BTreeSet::new();
        let first = execute(
            &context,
            &json!({}),
            ApprovalStatus::Unapproved,
            invocation(&cancelled, &confirmed, &domains),
        )?;
        assert!(!first.is_error, "{}", first.text);
        assert!(first.approval.is_some(), "{}", first.text);
        let _second = execute(
            &context,
            &json!({}),
            ApprovalStatus::Approved,
            invocation(&cancelled, &confirmed, &domains),
        )?;
        let records = crate::session::read_records(session.directory())
            .map_err(|error| -> Box<dyn Error> { error.to_string().into() })?;
        let checkpoints = records
            .iter()
            .filter(|record| matches!(record, crate::session::Record::Checkpoint(_)))
            .count();
        let targets = records
            .iter()
            .filter(|record| matches!(record, crate::session::Record::WriteTarget { .. }))
            .count();
        // 段の場所の形は下見で本物を書き換えないので、下見の前の時点を作らない。
        let expected = if context.package_preview == PreviewShape::InPlace {
            2
        } else {
            1
        };
        assert_eq!(checkpoints, expected, "checkpoints={checkpoints}");
        assert_eq!(targets, expected, "targets={targets}");
        Ok(())
    }

    // 関門: 終了状態が 0 でないときも、書いた後の内容を B0 に戻す。
    #[test]
    fn nonzero_exit_restores_before() -> Result<(), Box<dyn Error>> {
        let fixture = Fixture::new()?;
        let context = fixture.context()?;
        let root = context.project.real_path().to_path_buf();
        let after = "changed\n".to_owned();
        let stdout = output(&root).into_bytes();
        *context.package_launch.lock().map_err(|_| "poisoned")? = Some(Box::new(
            move |_arguments: &[OsString],
                  _cwd: &Path,
                  package: &Path|
                  -> Result<PackageRun, String> {
                fs::write(package, &after).map_err(|error| error.to_string())?;
                Ok(PackageRun {
                    code: 1,
                    stdout: stdout.clone(),
                    pid: Some(12345),
                    ..PackageRun::default()
                })
            },
        ));
        let cancelled = AtomicBool::new(false);
        let confirmed = BTreeMap::new();
        let domains = BTreeSet::new();
        let result = execute(
            &context,
            &json!({}),
            ApprovalStatus::Unapproved,
            invocation(&cancelled, &confirmed, &domains),
        )?;
        assert!(result.is_error);
        assert_eq!(result.processor_launches, 1);
        assert!(result.approval.is_none());
        assert_eq!(fs::read(fixture.package())?, BEFORE.as_bytes());
        Ok(())
    }

    // 関門: 子の番号を確かめた枝では、ほかの番号の一時ファイルは報告だけにして失敗にしない。
    #[test]
    fn other_temporary_files_are_reported_without_failing() -> Result<(), Box<dyn Error>> {
        let fixture = Fixture::new()?;
        // 根のほかの番号の一時ファイルを探すのは、本物を書き換える形だけである。
        let mut context = fixture.context()?;
        context.package_preview = PreviewShape::InPlace;
        let root = context.project.real_path().to_path_buf();
        let stdout = output(&root).into_bytes();
        let after = AFTER.to_owned();
        *context.package_launch.lock().map_err(|_| "poisoned")? = Some(Box::new(
            move |_arguments: &[OsString],
                  _cwd: &Path,
                  package: &Path|
                  -> Result<PackageRun, String> {
                fs::write(package, &after).map_err(|error| error.to_string())?;
                fs::write(package.with_file_name(".package.bnt.package-999"), "other")
                    .map_err(|error| error.to_string())?;
                Ok(PackageRun {
                    stdout: stdout.clone(),
                    pid: Some(12345),
                    ..PackageRun::default()
                })
            },
        ));
        let cancelled = AtomicBool::new(false);
        let confirmed = BTreeMap::new();
        let domains = BTreeSet::new();
        let first = execute(
            &context,
            &json!({}),
            ApprovalStatus::Unapproved,
            invocation(&cancelled, &confirmed, &domains),
        )?;
        assert!(!first.is_error, "{}", first.text);
        assert_eq!(first.processor_launches, 1);
        assert!(first.approval.is_some(), "{}", first.text);
        assert!(first.text.contains("999"), "{}", first.text);
        assert!(fixture.project().join(".package.bnt.package-999").exists());
        let second = execute(
            &context,
            &json!({}),
            ApprovalStatus::Approved,
            invocation(&cancelled, &confirmed, &domains),
        )?;
        assert!(!second.is_error, "{}", second.text);
        assert!(second.text.contains("999"), "{}", second.text);
        assert_eq!(second.processor_launches, 0);
        Ok(())
    }

    // 関門: E0126 は primary を持たない。E0911 は main.bnt を入口にした重なりだけを断る。
    #[test]
    fn main_bnt_diagnostics_use_the_exact_message() -> Result<(), Box<dyn Error>> {
        let cases = [
            ("E0126", "cannot write `{root}/main.bnt`", true),
            (
                "E0911",
                "`language` is written both at the start of `{root}/main.bnt` and in `package.bnt`",
                true,
            ),
            (
                "E0911",
                "`dependency` is written both at the start of `{root}/main.bnt` and in `package.bnt`",
                true,
            ),
            (
                "E0911",
                "`language` is written both at the start of `{root}/other.bnt` and in `package.bnt`",
                false,
            ),
            ("E0126", "cannot write `{root}/other.bnt`", false),
        ];
        for (code, template, is_main) in cases {
            let fixture = Fixture::new()?;
            let context = fixture.context()?;
            let root = context.project.real_path().display().to_string();
            let message = template.replace("{root}", &root);
            let line = serde_json::json!({
                "kind": "check",
                "severity": "error",
                "code": code,
                "message": message,
                "primary": null,
                "secondary": [],
                "notes": [],
                "helps": []
            })
            .to_string()
                + "\n";
            *context.package_launch.lock().map_err(|_| "poisoned")? = Some(Box::new(
                move |_arguments: &[OsString], _cwd: &Path, _package: &Path| {
                    Ok(PackageRun {
                        code: 2,
                        stderr: line.clone().into_bytes(),
                        ..PackageRun::default()
                    })
                },
            ));
            let cancelled = AtomicBool::new(false);
            let confirmed = BTreeMap::new();
            let domains = BTreeSet::new();
            let result = execute(
                &context,
                &json!({}),
                ApprovalStatus::Unapproved,
                invocation(&cancelled, &confirmed, &domains),
            )?;
            assert!(result.is_error);
            assert_eq!(result.processor_launches, 1);
            if is_main {
                assert_eq!(
                    result.text,
                    text::PACKAGE_MISSING_OR_MAIN,
                    "{code} {message}"
                );
            } else {
                assert_ne!(
                    result.text,
                    text::PACKAGE_MISSING_OR_MAIN,
                    "{code} {message}"
                );
                assert!(
                    result.text.contains("Nothing was written"),
                    "{}",
                    result.text
                );
            }
            assert_eq!(fs::read(fixture.package())?, BEFORE.as_bytes());
        }
        Ok(())
    }

    // 関門: 下見が package.bnt を一時ファイルの名前へ移したら、B0 を作り直してから片付ける。
    #[test]
    fn missing_package_after_preview_is_restored_and_cleaned() -> Result<(), Box<dyn Error>> {
        let fixture = Fixture::new()?;
        // 本物の package.bnt が消えたときの書き戻しは、本物を書き換える形だけの後始末である。
        let mut context = fixture.context()?;
        context.package_preview = PreviewShape::InPlace;
        let pid = 424_242_u32;
        *context.package_launch.lock().map_err(|_| "poisoned")? = Some(Box::new(
            move |_arguments: &[OsString],
                  _cwd: &Path,
                  package: &Path|
                  -> Result<PackageRun, String> {
                fs::rename(
                    package,
                    package.with_file_name(format!(".package.bnt.package-{pid}")),
                )
                .map_err(|error| error.to_string())?;
                Ok(PackageRun {
                    pid: Some(pid),
                    ..PackageRun::default()
                })
            },
        ));
        let cancelled = AtomicBool::new(false);
        let confirmed = BTreeMap::new();
        let domains = BTreeSet::new();
        let result = execute(
            &context,
            &json!({}),
            ApprovalStatus::Unapproved,
            invocation(&cancelled, &confirmed, &domains),
        )?;
        assert!(result.is_error);
        assert_eq!(result.processor_launches, 1);
        assert!(result.approval.is_none());
        assert_eq!(result.text, text::PACKAGE_MISSING_AFTER);
        assert_eq!(fs::read(fixture.package())?, BEFORE.as_bytes());
        assert!(
            !fixture
                .project()
                .join(format!(".package.bnt.package-{pid}"))
                .exists()
        );
        Ok(())
    }

    // 関門: 子が残りうるときは、B0 に戻した後でも書き換えうるので会話を止める。
    #[test]
    fn leftovers_restore_before_and_stop_the_run() -> Result<(), Box<dyn Error>> {
        let fixture = Fixture::new()?;
        let context = fixture.context()?;
        let root = context.project.real_path().to_path_buf();
        let stdout = output(&root).into_bytes();
        let after = AFTER.to_owned();
        *context.package_launch.lock().map_err(|_| "poisoned")? = Some(Box::new(
            move |_arguments: &[OsString],
                  _cwd: &Path,
                  package: &Path|
                  -> Result<PackageRun, String> {
                fs::write(package, &after).map_err(|error| error.to_string())?;
                Ok(PackageRun {
                    leftovers: true,
                    stdout: stdout.clone(),
                    pid: Some(12345),
                    ..PackageRun::default()
                })
            },
        ));
        let cancelled = AtomicBool::new(false);
        let confirmed = BTreeMap::new();
        let domains = BTreeSet::new();
        let result = execute(
            &context,
            &json!({}),
            ApprovalStatus::Unapproved,
            invocation(&cancelled, &confirmed, &domains),
        )?;
        assert!(result.is_error);
        assert_eq!(result.processor_launches, 1);
        assert!(result.stop_run.is_some());
        assert_eq!(result.text.matches(text::PACKAGE_LEFTOVERS).count(), 1);
        assert_eq!(fs::read(fixture.package())?, BEFORE.as_bytes());
        Ok(())
    }

    // 関門: 取り消しで止めたときも B0 に戻し、確認を求めない。
    #[test]
    fn cancelled_preview_restores_before() -> Result<(), Box<dyn Error>> {
        let fixture = Fixture::new()?;
        let context = fixture.context()?;
        let root = context.project.real_path().to_path_buf();
        let stdout = output(&root).into_bytes();
        let after = AFTER.to_owned();
        *context.package_launch.lock().map_err(|_| "poisoned")? = Some(Box::new(
            move |_arguments: &[OsString],
                  _cwd: &Path,
                  package: &Path|
                  -> Result<PackageRun, String> {
                fs::write(package, &after).map_err(|error| error.to_string())?;
                Ok(PackageRun {
                    cancelled: true,
                    stdout: stdout.clone(),
                    pid: Some(12345),
                    ..PackageRun::default()
                })
            },
        ));
        let cancelled = AtomicBool::new(false);
        let confirmed = BTreeMap::new();
        let domains = BTreeSet::new();
        let result = execute(
            &context,
            &json!({}),
            ApprovalStatus::Unapproved,
            invocation(&cancelled, &confirmed, &domains),
        )?;
        assert!(result.is_error);
        assert_eq!(result.processor_launches, 1);
        assert!(result.approval.is_none());
        assert_eq!(fs::read(fixture.package())?, BEFORE.as_bytes());
        Ok(())
    }

    // 関門: 子自身の名前は、ほかの番号の報告に混ぜない。
    #[test]
    fn other_temporary_report_excludes_the_child_name() -> Result<(), Box<dyn Error>> {
        let fixture = Fixture::new()?;
        let context = fixture.context()?;
        fs::write(fixture.project().join(".package.bnt.package-111"), "child")?;
        fs::write(fixture.project().join(".package.bnt.package-222"), "other")?;
        let names = remaining_temporary_names(&context, Some(".package.bnt.package-111"));
        assert_eq!(names, [".package.bnt.package-222"]);
        let names = remaining_temporary_names(&context, None);
        assert_eq!(
            names,
            [".package.bnt.package-111", ".package.bnt.package-222"]
        );
        Ok(())
    }

    // 関門: 起動した後の出力の読み取りの失敗も、起動を 1 として数える。
    #[test]
    fn unreadable_output_after_launch_counts_one() -> Result<(), Box<dyn Error>> {
        let fixture = Fixture::new()?;
        let context = fixture.context()?;
        *context.package_launch.lock().map_err(|_| "poisoned")? = Some(Box::new(
            move |_arguments: &[OsString],
                  _cwd: &Path,
                  _package: &Path|
                  -> Result<PackageRun, String> {
                Ok(PackageRun {
                    stdout: b"unknown output\n".to_vec(),
                    pid: Some(12345),
                    ..PackageRun::default()
                })
            },
        ));
        let cancelled = AtomicBool::new(false);
        let confirmed = BTreeMap::new();
        let domains = BTreeSet::new();
        let result = execute(
            &context,
            &json!({}),
            ApprovalStatus::Unapproved,
            invocation(&cancelled, &confirmed, &domains),
        )?;
        assert!(result.is_error);
        assert_eq!(result.processor_launches, 1);
        assert_eq!(result.text, text::PACKAGE_OUTPUT_UNREADABLE);
        Ok(())
    }

    // 関門: 子の一時ファイルを消せないときも、起動を 1 として数え、ほかの名前だけを報告する。
    #[test]
    fn temp_left_after_launch_counts_one_and_excludes_the_child_name() -> Result<(), Box<dyn Error>>
    {
        let fixture = Fixture::new()?;
        // 根に残った子の番号の一時ファイルを調べるのは、本物を書き換える形だけである。
        let mut context = fixture.context()?;
        context.package_preview = PreviewShape::InPlace;
        let child = fixture.project().join(".package.bnt.package-12345");
        let other = fixture.project().join(".package.bnt.package-999");
        fs::create_dir(&child)?;
        fs::write(&other, "other")?;
        let root = context.project.real_path().to_path_buf();
        let stdout = output(&root).into_bytes();
        let after = AFTER.to_owned();
        *context.package_launch.lock().map_err(|_| "poisoned")? = Some(Box::new(
            move |_arguments: &[OsString],
                  _cwd: &Path,
                  package: &Path|
                  -> Result<PackageRun, String> {
                fs::write(package, &after).map_err(|error| error.to_string())?;
                Ok(PackageRun {
                    stdout: stdout.clone(),
                    pid: Some(12345),
                    ..PackageRun::default()
                })
            },
        ));
        let cancelled = AtomicBool::new(false);
        let confirmed = BTreeMap::new();
        let domains = BTreeSet::new();
        let result = execute(
            &context,
            &json!({}),
            ApprovalStatus::Unapproved,
            invocation(&cancelled, &confirmed, &domains),
        )?;
        assert!(result.is_error);
        assert_eq!(result.processor_launches, 1);
        assert_eq!(result.text.matches(text::PACKAGE_TEMP_LEFT).count(), 1);
        let other_line = result
            .text
            .lines()
            .find(|line| line.starts_with("Other processor temporary files"))
            .ok_or("missing other temporary report")?;
        assert!(
            !other_line.contains("package.bnt.package-12345"),
            "{other_line}"
        );
        assert!(
            other_line.contains("package.bnt.package-999"),
            "{other_line}"
        );
        assert_eq!(fs::read(fixture.package())?, BEFORE.as_bytes());
        Ok(())
    }

    fn assert_no_stage(fixture: &Fixture) -> Result<(), Box<dyn Error>> {
        let entries = fs::read_dir(fixture.scratch())?.collect::<Result<Vec<_>, _>>()?;
        assert!(
            entries.is_empty(),
            "stage left: {:?}",
            entries
                .iter()
                .map(std::fs::DirEntry::file_name)
                .collect::<Vec<_>>()
        );
        Ok(())
    }

    // 関門: 下見の方針は本物の根の package.bnt を指し、S のパスを JSON に入れない。
    #[test]
    fn the_preview_policy_names_the_real_package_and_not_the_stage() -> Result<(), Box<dyn Error>> {
        for shape in [PreviewShape::InPlace, PreviewShape::Staged] {
            let fixture = Fixture::new()?;
            let mut context = fixture.context()?;
            context.package_preview = shape;
            let source = package_source(&context)?;
            let stage = if shape == PreviewShape::Staged {
                Some(Stage::create(&context, &source)?)
            } else {
                None
            };
            let run = context.run.as_ref().ok_or("missing run context")?;
            let policy = preview_policy(run, &source.path).map_err(|error| error.to_string())?;
            assert_eq!(
                policy.config().replaceable_file.as_deref(),
                Some(source.path.as_path()),
                "{shape:?}"
            );
            let json = serde_json::to_string(&policy)?;
            assert!(
                json.contains(source.path.to_string_lossy().as_ref()),
                "{shape:?}: {json}"
            );
            if let Some(stage) = stage {
                let stage_path = stage.path.to_string_lossy().into_owned();
                assert!(
                    !json.contains(&stage_path),
                    "the stage path is in the policy: {json}"
                );
                stage
                    .remove()
                    .map_err(|error| -> Box<dyn Error> { error.into() })?;
            }
        }
        Ok(())
    }

    // 関門: 起動に渡す根と package.bnt が、本物の根の package.bnt でなければ断る。
    #[test]
    fn launch_refuses_a_package_that_is_not_the_root_package() -> Result<(), Box<dyn Error>> {
        let fixture = Fixture::new()?;
        let context = fixture.context()?;
        let source = package_source(&context)?;
        let stage = Stage::create(&context, &source)?;
        let cancelled = AtomicBool::new(false);
        let error = match launch(
            &context,
            context.project.real_path(),
            &stage.package,
            None,
            &cancelled,
            Some(&stage),
        ) {
            Ok(_) => return Err("the staged package was accepted".into()),
            Err(error) => error,
        };
        assert_eq!(error.to_string(), text::PACKAGE_CONTEXT);
        let error = match launch(
            &context,
            &fixture.root,
            &source.path,
            None,
            &cancelled,
            Some(&stage),
        ) {
            Ok(_) => return Err("a different root was accepted".into()),
            Err(error) => error,
        };
        assert_eq!(error.to_string(), text::PACKAGE_CONTEXT);
        stage
            .remove()
            .map_err(|error| -> Box<dyn Error> { error.into() })?;
        Ok(())
    }

    // 関門: 二つの形のどちらでも、下見は本物を変えず、許された後の呼び出しだけが本物を書く。
    #[test]
    fn both_preview_shapes_keep_the_real_package_until_approval() -> Result<(), Box<dyn Error>> {
        for shape in [PreviewShape::InPlace, PreviewShape::Staged] {
            let fixture = Fixture::new()?;
            let mut context = fixture.context()?;
            context.package_preview = shape;
            launcher(&context, true, run_status(PackageRun::default()))?;
            let cancelled = AtomicBool::new(false);
            let confirmed = BTreeMap::new();
            let domains = BTreeSet::new();
            let first = execute(
                &context,
                &json!({}),
                ApprovalStatus::Unapproved,
                invocation(&cancelled, &confirmed, &domains),
            )?;
            assert!(!first.is_error, "{shape:?}: {}", first.text);
            assert!(first.approval.is_some(), "{shape:?}: {}", first.text);
            assert_eq!(fs::read(fixture.package())?, BEFORE.as_bytes());
            if shape == PreviewShape::Staged {
                assert_no_stage(&fixture)?;
            }
            let second = execute(
                &context,
                &json!({}),
                ApprovalStatus::Approved,
                invocation(&cancelled, &confirmed, &domains),
            )?;
            assert!(!second.is_error, "{shape:?}: {}", second.text);
            assert_eq!(fs::read(fixture.package())?, AFTER.as_bytes());
        }
        Ok(())
    }

    // 関門: 段の場所の形は、下見の前に巻き戻しの時点を作らず、読んだ版も消さない。
    #[test]
    fn staged_preview_keeps_the_read_version() -> Result<(), Box<dyn Error>> {
        for shape in [PreviewShape::InPlace, PreviewShape::Staged] {
            let fixture = Fixture::new()?;
            let mut context = fixture.context()?;
            context.package_preview = shape;
            launcher(&context, true, run_status(PackageRun::default()))?;
            let package = fixture.package();
            let version = FileVersion::from_metadata(&fs::metadata(&package)?);
            context
                .read_versions
                .lock()
                .map_err(|_| "poisoned")?
                .insert(package.clone(), version);
            let cancelled = AtomicBool::new(false);
            let confirmed = BTreeMap::new();
            let domains = BTreeSet::new();
            let result = execute(
                &context,
                &json!({}),
                ApprovalStatus::Unapproved,
                invocation(&cancelled, &confirmed, &domains),
            )?;
            assert!(!result.is_error, "{shape:?}: {}", result.text);
            let kept = context
                .read_versions
                .lock()
                .map_err(|_| "poisoned")?
                .contains_key(&package);
            assert_eq!(kept, shape == PreviewShape::Staged, "{shape:?}");
        }
        Ok(())
    }

    // 関門: 段の場所の package.bnt が通常のファイルで固いリンクが一つでなければ、読まずに断る。
    #[test]
    fn staged_preview_refuses_an_unsafe_stage_copy() -> Result<(), Box<dyn Error>> {
        for kind in ["symlink", "hardlink", "directory"] {
            let fixture = Fixture::new()?;
            let mut context = fixture.context()?;
            context.package_preview = PreviewShape::Staged;
            let outside = fixture.root.join("outside.bnt");
            fs::write(&outside, BEFORE)?;
            *context.package_launch.lock().map_err(|_| "poisoned")? = Some(Box::new(
                move |_arguments: &[OsString], _cwd: &Path, package: &Path| {
                    fs::remove_file(package).map_err(|error| error.to_string())?;
                    match kind {
                        "symlink" => {
                            symlink(&outside, package).map_err(|error| error.to_string())?
                        }
                        "hardlink" => {
                            fs::hard_link(&outside, package).map_err(|error| error.to_string())?;
                        }
                        "directory" => {
                            fs::create_dir(package).map_err(|error| error.to_string())?;
                        }
                        _ => return Err("unknown kind".into()),
                    }
                    Ok(PackageRun::default())
                },
            ));
            let cancelled = AtomicBool::new(false);
            let confirmed = BTreeMap::new();
            let domains = BTreeSet::new();
            let result = execute(
                &context,
                &json!({}),
                ApprovalStatus::Unapproved,
                invocation(&cancelled, &confirmed, &domains),
            )?;
            assert!(result.is_error, "{kind}");
            assert!(result.approval.is_none(), "{kind}");
            assert_eq!(fs::read(fixture.package())?, BEFORE.as_bytes(), "{kind}");
            assert_no_stage(&fixture)?;
        }
        Ok(())
    }

    // 関門: 下見の間に本物の package.bnt が変わったら、S の結果を使わずに断る。
    #[test]
    fn staged_preview_refuses_when_the_real_package_changed() -> Result<(), Box<dyn Error>> {
        let fixture = Fixture::new()?;
        let mut context = fixture.context()?;
        context.package_preview = PreviewShape::Staged;
        let root = context.project.real_path().to_path_buf();
        let stdout = output(&root).into_bytes();
        let after = AFTER.to_owned();
        let real = fixture.package();
        *context.package_launch.lock().map_err(|_| "poisoned")? = Some(Box::new(
            move |_arguments: &[OsString], _cwd: &Path, package: &Path| {
                fs::write(package, &after).map_err(|error| error.to_string())?;
                fs::write(&real, "changed\n").map_err(|error| error.to_string())?;
                Ok(PackageRun {
                    stdout: stdout.clone(),
                    ..PackageRun::default()
                })
            },
        ));
        let cancelled = AtomicBool::new(false);
        let confirmed = BTreeMap::new();
        let domains = BTreeSet::new();
        let result = execute(
            &context,
            &json!({}),
            ApprovalStatus::Unapproved,
            invocation(&cancelled, &confirmed, &domains),
        )?;
        assert!(result.is_error);
        assert!(result.approval.is_none());
        assert_eq!(result.text, text::PACKAGE_CHANGED_DURING_PREVIEW);
        assert_eq!(fs::read(fixture.package())?, b"changed\n");
        assert_no_stage(&fixture)?;
        Ok(())
    }

    // 関門: S を消せないときは、確認の候補を残したまま、結果の文に消せなかったことを書く。
    #[test]
    fn a_stage_removal_failure_is_reported_without_failing_the_preview()
    -> Result<(), Box<dyn Error>> {
        let fixture = Fixture::new()?;
        let mut context = fixture.context()?;
        context.package_preview = PreviewShape::Staged;
        let root = context.project.real_path().to_path_buf();
        let stdout = output(&root).into_bytes();
        let after = AFTER.to_owned();
        *context.package_launch.lock().map_err(|_| "poisoned")? = Some(Box::new(
            move |_arguments: &[OsString], _cwd: &Path, package: &Path| {
                fs::write(package, &after).map_err(|error| error.to_string())?;
                let leftover = package.with_file_name("leftover");
                fs::create_dir(&leftover).map_err(|error| error.to_string())?;
                fs::write(leftover.join("keep"), "x").map_err(|error| error.to_string())?;
                Ok(PackageRun {
                    stdout: stdout.clone(),
                    ..PackageRun::default()
                })
            },
        ));
        let cancelled = AtomicBool::new(false);
        let confirmed = BTreeMap::new();
        let domains = BTreeSet::new();
        let result = execute(
            &context,
            &json!({}),
            ApprovalStatus::Unapproved,
            invocation(&cancelled, &confirmed, &domains),
        )?;
        assert!(!result.is_error, "{}", result.text);
        assert!(result.approval.is_some(), "{}", result.text);
        assert!(
            result
                .text
                .contains("preview directory could not be removed"),
            "{}",
            result.text
        );
        assert_eq!(fs::read(fixture.package())?, BEFORE.as_bytes());
        Ok(())
    }

    // 関門: bubblewrap の起動の失敗を、処理系の診断として読まない。
    #[test]
    fn a_view_failure_is_not_read_as_a_processor_diagnostic() -> Result<(), Box<dyn Error>> {
        let fixture = Fixture::new()?;
        let mut context = fixture.context()?;
        context.package_preview = PreviewShape::Staged;
        *context.package_launch.lock().map_err(|_| "poisoned")? = Some(Box::new(
            move |_arguments: &[OsString], _cwd: &Path, _package: &Path| {
                Ok(PackageRun {
                    code: 1,
                    stderr: b"bwrap: Can't bind mount /project/sub on /project/sub: No such file or directory\n"
                        .to_vec(),
                    ..PackageRun::default()
                })
            },
        ));
        let cancelled = AtomicBool::new(false);
        let confirmed = BTreeMap::new();
        let domains = BTreeSet::new();
        let result = execute(
            &context,
            &json!({}),
            ApprovalStatus::Unapproved,
            invocation(&cancelled, &confirmed, &domains),
        )?;
        assert!(result.is_error);
        assert_eq!(result.processor_launches, 1);
        assert_eq!(result.text, text::PACKAGE_VIEW_FAILED);
        assert_eq!(fs::read(fixture.package())?, BEFORE.as_bytes());
        assert_no_stage(&fixture)?;
        Ok(())
    }

    // 関門: S の写しは、元の package.bnt の許可のビットを写す。
    #[test]
    fn the_stage_copy_uses_the_original_permission_bits() -> Result<(), Box<dyn Error>> {
        let fixture = Fixture::new()?;
        fs::set_permissions(fixture.package(), fs::Permissions::from_mode(0o754))?;
        let mut context = fixture.context()?;
        context.package_preview = PreviewShape::Staged;
        let root = context.project.real_path().to_path_buf();
        let stdout = output(&root).into_bytes();
        let after = AFTER.to_owned();
        *context.package_launch.lock().map_err(|_| "poisoned")? = Some(Box::new(
            move |_arguments: &[OsString], _cwd: &Path, package: &Path| {
                let mode = fs::metadata(package)
                    .map_err(|error| error.to_string())?
                    .permissions()
                    .mode()
                    & 0o7777;
                if mode != 0o754 {
                    return Err(format!("mode {mode:o}"));
                }
                fs::write(package, &after).map_err(|error| error.to_string())?;
                Ok(PackageRun {
                    stdout: stdout.clone(),
                    ..PackageRun::default()
                })
            },
        ));
        let cancelled = AtomicBool::new(false);
        let confirmed = BTreeMap::new();
        let domains = BTreeSet::new();
        let result = execute(
            &context,
            &json!({}),
            ApprovalStatus::Unapproved,
            invocation(&cancelled, &confirmed, &domains),
        )?;
        assert!(!result.is_error, "{}", result.text);
        assert!(result.approval.is_some(), "{}", result.text);
        Ok(())
    }
}
