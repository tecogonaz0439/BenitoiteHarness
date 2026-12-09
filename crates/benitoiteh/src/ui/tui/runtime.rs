//! 待ちと終了を一か所に置き、端末なしでもシグナルと受信の継続を確かめる（実装プラン P4-06）。

use std::io::{self, Read, Write};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crossterm::event::Event;

use super::selection::PendingMove;
use super::{Action, Command, NewSession, RunControl, Screen, Worker};
use crate::agent::AgentError;

/// 働き手・承認・入力スレッドから UI の待ちを即座に起こす軽量な通知口。
#[derive(Debug)]
pub struct WakeNotifier {
    write: Arc<UnixStream>,
}

impl Clone for WakeNotifier {
    fn clone(&self) -> Self {
        Self {
            write: Arc::clone(&self.write),
        }
    }
}

impl WakeNotifier {
    /// 非ブロックで一バイト書き込み、ポーリング待ちを即座に起床させる。
    pub fn notify(&self) {
        let mut stream = &*self.write;
        let _ignored = stream.write(&[1]);
    }
}

/// UI 側が `poll` で待つ自己パイプの読み取り口。
#[derive(Debug)]
pub struct WakeReceiver {
    read: UnixStream,
    notifier: WakeNotifier,
}

impl WakeReceiver {
    /// 対応する通知口の複製を返す。
    pub fn notifier(&self) -> WakeNotifier {
        self.notifier.clone()
    }

    /// 溜まった起床の印を非ブロックで空にする。
    pub fn drain(&self) {
        let mut stream = &self.read;
        let mut buffer = [0_u8; 64];
        loop {
            match stream.read(&mut buffer) {
                Ok(0) => break,
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
    }
}

impl AsFd for WakeReceiver {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.read.as_fd()
    }
}

/// 端末入力と Worker 事象を一つの待ちで受けるための非ブロック自己パイプを作る。
pub fn wake_channel() -> io::Result<(WakeNotifier, WakeReceiver)> {
    let (read, write) = UnixStream::pair()?;
    read.set_nonblocking(true)?;
    write.set_nonblocking(true)?;
    let notifier = WakeNotifier {
        write: Arc::new(write),
    };
    Ok((notifier.clone(), WakeReceiver { read, notifier }))
}

/// 置き換える外部依存は端末の入力だけとする（設計書 07-01「Test principles」）。
pub trait InputSource {
    /// 指定時間以内に届いた入力をまとめて返す。連続する Resize は一回の描画にまとまる。
    fn poll(&mut self, wait: Duration) -> io::Result<Vec<Event>>;
    /// 読み取った時刻を保つ入力。端末は一件ずつ読み取った直後の時計を添える。
    fn poll_timed(&mut self, wait: Duration) -> io::Result<Vec<(Event, Instant)>> {
        Ok(self
            .poll(wait)?
            .into_iter()
            .map(|event| (event, Instant::now()))
            .collect())
    }
    /// 働き手や承認からの割り込みで待ちを起こすための通知口。
    fn worker_waker(&self) -> Option<WakeNotifier> {
        None
    }
    /// 働き手を排水する直前に、溜まった起床の印を取り除く。
    fn clear_worker_wake(&mut self) {}
    /// 表示直後のキーと貼り付けを捨て、Resize と Ctrl+C は受ける。
    fn discard_pending(&mut self) -> io::Result<Vec<(Event, Instant)>> {
        Ok(self
            .poll_timed(Duration::ZERO)?
            .into_iter()
            .filter(|(event, _)| {
                matches!(event, Event::Resize(_, _)) || super::confirmation::is_interrupt(event)
            })
            .collect())
    }
    /// 終了シグナルの累計。キーだけを持つ入力元ではゼロとする。
    fn termination_count(&mut self) -> io::Result<usize> {
        Ok(0)
    }
    /// 端末を外部のプログラムに渡して `task` を動かし、終わったら取り戻す。
    /// 端末を持たない入力元では、そのまま動かす（設計書 05-02「Input handling」）。
    fn suspend(&mut self, task: &mut dyn FnMut() -> io::Result<bool>) -> io::Result<bool> {
        task()
    }
}

/// 画面の書き込みか、ループと記録の失敗。
#[derive(Debug)]
pub enum TuiError {
    /// 端末の入出力。
    Io(io::Error),
    /// ループとセッションの記録。
    Agent(AgentError),
}

impl std::fmt::Display for TuiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => error.fmt(f),
            Self::Agent(error) => error.fmt(f),
        }
    }
}
impl std::error::Error for TuiError {}

// End 待ちの途中の即時終了や I/O の失敗でも、新しい記録を終えてから破棄する。
struct PendingSession(Option<NewSession>);
impl PendingSession {
    fn end(&mut self) -> Result<(), AgentError> {
        if let Some(mut prepared) = self.0.take() {
            prepared.agent.end(super::text::NEW_SESSION_ABORTED)?;
        }
        Ok(())
    }
}
impl Drop for PendingSession {
    fn drop(&mut self) {
        let _ended = self.end();
    }
}

type SessionFactory<'a> = dyn FnMut(
        &mut Screen,
        &mut dyn InputSource,
        &mut dyn Write,
        &crate::agent::AgentStatus,
        &crate::session::Session,
        Option<crate::session::ForkTarget>,
    ) -> Result<NewSession, String>
    + 'a;

/// 入力とイベントをまとめて一回描く。終了中も、仕事が戻るまで受信を続ける。
pub fn run(
    screen: &mut Screen,
    mut worker: Worker,
    input: &mut impl InputSource,
    output: &mut impl Write,
    terminated: &AtomicBool,
    mut cursor_position: impl FnMut(u16),
    new_session: &mut SessionFactory<'_>,
) -> Result<u8, TuiError> {
    let mut pending_new: Option<PendingSession> = None;
    let worker_wake = input.worker_waker();
    let has_wake = worker_wake.is_some();
    let started = Instant::now();
    let mut processing_since = worker.is_running().then(Instant::now);
    let mut next_tick = Instant::now();
    let mut exiting = false;
    let mut status = 0;
    let mut error = None;
    let mut output_failed = false;
    let mut input_failed = false;
    let mut redraw = true;
    let mut pending_input = Vec::new();
    loop {
        // 働き手と秘密・承認を読む直前に起床の印を消し、描画中の通知を取りこぼさない。
        input.clear_worker_wake();
        match input.termination_count() {
            // Worker の Drop は窓口を閉じるが Agent は join しない。二度目は記録を待たない。
            Ok(count) if count >= 2 => {
                if worker.is_rewinding() {
                    screen.interrupted_rewind = screen.before_rewind.clone();
                }
                return Ok(130);
            }
            Ok(_) => {}
            Err(failure) => {
                error = Some(TuiError::Io(failure));
                exiting = true;
                worker.cancel();
            }
        }
        if terminated.load(Ordering::Acquire) {
            if worker.is_rewinding() {
                screen.operation = Some(super::text::WAIT_REWIND);
            }
            redraw |= screen.cancellation_notice();
            exiting = true;
            status = 130;
            worker.cancel();
        }
        let was_running = worker.is_running();
        match worker.drain(screen) {
            Ok(changed) => redraw |= changed,
            Err(failure) => {
                screen.notice(&failure.to_string());
                error = Some(TuiError::Agent(failure));
                exiting = true;
                worker.cancel();
                redraw = true;
            }
        }
        // End の受信中に届いた合図も、準備した Agent を起動する直前に調べる。
        if pending_new.is_some() && terminated.load(Ordering::Acquire) {
            exiting = true;
            status = 130;
        }
        if exiting && let Some(mut pending) = pending_new.take() {
            pending.end().map_err(TuiError::Agent)?;
        }
        if !exiting
            && worker.ended()
            && let Some(mut prepared) = pending_new.take().and_then(|mut pending| pending.0.take())
        {
            worker.close().map_err(TuiError::Agent)?;
            if let Some(activate) = prepared.activate.take() {
                activate();
            }
            screen.status = prepared.status;
            screen.status.estimate = prepared.agent.context_estimate();
            screen.startup(prepared.diagnostics);
            screen.before_rewind = None;
            screen.followups.clear();
            if let Some(request) = prepared.restored_request.take() {
                screen.restore_request(&request);
            }
            let (mut approver, approvals) = crate::approval::InteractiveApprover::channel();
            if let Some(wake) = &worker_wake {
                let wake = wake.clone();
                approver = approver.with_wake(Arc::new(move || wake.notify()));
            }
            worker = Worker::start_with_wake(
                prepared.agent.with_interactive_approver(approver),
                prepared.session,
                worker_wake.clone(),
            )
            .map_err(TuiError::Io)?
            .with_approval_requests(approvals);
            redraw = true;
        }
        if was_running && !worker.is_running() {
            processing_since = None;
        }
        if exiting {
            if worker.is_rewinding() {
                screen.operation = Some(super::text::WAIT_REWIND);
            }
            redraw |= screen.cancellation_notice();
            screen.cancel_confirmation();
        }
        if !exiting
            && !worker.is_running()
            && !screen.confirming()
            && screen.selection.is_none()
            && pending_new.is_none()
            && let Some(request) = screen.next_followup()
        {
            screen.show_request(&request);
            if let Err(failure) = worker.submit(request, RunControl::default()) {
                error = Some(TuiError::Agent(failure));
                exiting = true;
            }
            processing_since = Some(Instant::now());
            redraw = true;
        }
        let now = Instant::now();
        if redraw || (worker.is_running() && now >= next_tick) {
            if !output_failed {
                if let Err(failure) =
                    screen.draw(output, processing_since.map(|time| time.elapsed()))
                {
                    error = Some(TuiError::Io(failure));
                    output_failed = true;
                    exiting = true;
                    worker.cancel();
                }
                if !output_failed && let Err(failure) = screen.deliver_notification(output) {
                    error = Some(TuiError::Io(failure));
                    output_failed = true;
                    exiting = true;
                    worker.cancel();
                }
                if !output_failed && screen.presented(Instant::now()) {
                    pending_input.retain(|(event, _)| {
                        matches!(event, Event::Resize(_, _))
                            || super::confirmation::is_interrupt(event)
                    });
                    match input.discard_pending() {
                        Ok(events) => pending_input.extend(events),
                        Err(failure) => {
                            error = Some(TuiError::Io(failure));
                            exiting = true;
                            worker.cancel();
                            screen.cancel_confirmation();
                        }
                    }
                }
                cursor_position(screen.rows_below_cursor());
            }
            redraw = false;
            next_tick = now.checked_add(Duration::from_secs(1)).unwrap_or(now);
        }
        if exiting && !worker.is_running() {
            break;
        }
        let interval = Duration::from_millis(if has_wake && !input_failed {
            250
        } else if worker.is_running() {
            33
        } else {
            250
        });
        let wait = if worker.is_running() {
            interval.min(next_tick.saturating_duration_since(Instant::now()))
        } else {
            interval
        };
        let events = if !pending_input.is_empty() {
            std::mem::take(&mut pending_input)
        } else if input_failed {
            std::thread::park_timeout(wait);
            Vec::new()
        } else {
            match input.poll_timed(wait) {
                Ok(events) => events,
                Err(failure) => {
                    error = Some(TuiError::Io(failure));
                    input_failed = true;
                    exiting = true;
                    worker.cancel();
                    Vec::new()
                }
            }
        };
        // 外からの INT はキーの Ctrl+C と区別し、次の依頼を始める前にも調べる。
        if terminated.load(Ordering::Acquire) {
            if worker.is_rewinding() {
                screen.operation = Some(super::text::WAIT_REWIND);
            }
            redraw |= screen.cancellation_notice();
            exiting = true;
            status = 130;
            worker.cancel();
        }
        for (event, read_at) in events {
            if exiting {
                match event {
                    Event::Resize(_, _) => {
                        screen.input(event, started.elapsed(), worker.is_running());
                        redraw = true;
                    }
                    Event::Key(key)
                        if key.kind == crossterm::event::KeyEventKind::Press
                            && key
                                .modifiers
                                .contains(crossterm::event::KeyModifiers::CONTROL)
                            && matches!(key.code, crossterm::event::KeyCode::Char('c' | 'd')) =>
                    {
                        if !worker.is_rewinding() {
                            return Ok(130);
                        }
                        screen.operation = Some(super::text::WAIT_REWIND);
                    }
                    Event::FocusGained | Event::FocusLost => {
                        screen.focus(&event);
                    }
                    Event::Key(_) | Event::Paste(_) | Event::Mouse(_) => {}
                }
                continue;
            }
            match screen.input_at(
                event,
                read_at,
                read_at.saturating_duration_since(started),
                worker.is_running(),
            ) {
                Action::None => {}
                Action::Submit(request) => {
                    screen.original_submission = None;
                    screen.show_request(&request);
                    let attachments = screen.take_attachments();
                    if let Err(failure) =
                        worker.submit_with_images(request, attachments, RunControl::default())
                    {
                        error = Some(TuiError::Agent(failure));
                        exiting = true;
                    }
                    processing_since = Some(Instant::now());
                }
                Action::Steer(value) => {
                    let submitted = screen.submitted(value);
                    if let Err(value) = worker.steer(submitted.text, submitted.original) {
                        screen.restore_input(value);
                    }
                }
                Action::FollowUp(value) => {
                    let submitted = screen.submitted(value);
                    screen.followups.push_back(submitted);
                }
                Action::Command(command) => {
                    let result = match command {
                        Command::Help => {
                            let help = screen.help();
                            for line in help.lines() {
                                screen.notice(line);
                            }
                            let templates = std::sync::Arc::clone(&screen.status.templates);
                            if !templates.is_empty() {
                                screen.notice(super::text::TEMPLATES_HEADING);
                                for template in templates.iter() {
                                    screen.notice(&super::text::template_line(
                                        &template.name,
                                        template.description.as_deref(),
                                    ));
                                }
                            }
                            Ok(())
                        }
                        Command::Editor if worker.is_running() => {
                            screen.notice(super::text::COMMAND_RUNNING);
                            Ok(())
                        }
                        Command::Editor => {
                            if let Err(notice) = edit(screen, input, output) {
                                screen.notice(&notice);
                            }
                            Ok(())
                        }
                        Command::Export(path) => {
                            screen.notice(&match export(
                                worker.session_directory(),
                                worker.current_status(),
                                path.as_deref(),
                            ) {
                                Ok(written) => super::text::exported(&written),
                                Err(error) => super::text::export_failed(&error),
                            });
                            Ok(())
                        }
                        Command::Init => match init_request(worker.current_status()) {
                            Ok(request) => {
                                screen.original_submission = None;
                                screen.show_request(&request);
                                worker.submit(request, RunControl::default())
                            }
                            Err(notice) => {
                                screen.notice(&notice);
                                Ok(())
                            }
                        },
                        Command::Status => worker.status(),
                        Command::Model(change) => worker.model(change),
                        Command::Compact(instructions) => {
                            screen.operation = Some(super::text::COMPACTING);
                            worker.compact(instructions)
                        }
                        Command::Rewind => worker.checkpoints(),
                        Command::Tree => worker.branches(),
                        Command::ForkBefore => worker.fork_requests(),
                        Command::PreviewBranch(target, scope) => {
                            worker.preview_branch(target, scope)
                        }
                        Command::PreviewRewind(checkpoint, scope) => {
                            worker.preview(checkpoint, scope)
                        }
                        Command::New | Command::Fork(_) => {
                            let target = if let Command::Fork(target) = command {
                                Some(target)
                            } else {
                                None
                            };
                            screen.notice(if target.is_some() {
                                super::text::STARTING_FORK
                            } else {
                                super::text::STARTING_NEW
                            });
                            screen.draw(output, None).map_err(TuiError::Io)?;
                            cursor_position(screen.rows_below_cursor());
                            let paused = worker.pause().map_err(TuiError::Agent)?;
                            // 信頼の確認は画面の途中でも同じ画面で行い、答えの後に
                            // 新しいセッションを始める（設計書 03-01「Project trust」）。
                            let prepared = new_session(
                                screen,
                                input,
                                output,
                                worker.current_status(),
                                &paused.session,
                                target,
                            );
                            drop(paused);
                            match prepared {
                                Ok(prepared) => {
                                    pending_new = Some(PendingSession(Some(prepared)));
                                    worker.end()
                                }
                                Err(error) => {
                                    screen.notice(&error);
                                    Ok(())
                                }
                            }
                        }
                    };
                    if let Err(failure) = result {
                        return Err(TuiError::Agent(failure));
                    }
                    if worker.is_running() {
                        processing_since = Some(Instant::now());
                    }
                }
                Action::CancelStep => {
                    if worker.is_rewinding() {
                        screen.operation = Some(super::text::WAIT_REWIND);
                    }
                    screen.cancellation_notice();
                    worker.cancel_step();
                }
                Action::Cancel => {
                    if worker.is_rewinding() {
                        screen.operation = Some(super::text::WAIT_REWIND);
                    }
                    screen.cancellation_notice();
                    worker.cancel();
                    screen.cancel_confirmation();
                }
                Action::Quit => {
                    if worker.is_rewinding() {
                        screen.operation = Some(super::text::WAIT_REWIND);
                    }
                    screen.cancellation_notice();
                    exiting = true;
                    worker.cancel();
                    screen.cancel_confirmation();
                }
            }
            // 確認の答えを受けた同じイベントで仕事を始める。後ろの /quit や
            // Ctrl+C が、まだ始めていない巻き戻しを捨てない（実装プラン P4-08）。
            if !worker.is_running()
                && !exiting
                && let Some(accepted) = screen.take_confirmation_result()
            {
                if accepted && let Some(preview) = &screen.pending_move {
                    screen.before_rewind = None;
                    match preview {
                        PendingMove::Rewind(preview) => {
                            worker
                                .rewind(
                                    preview.selected.checkpoint.id.clone(),
                                    preview.scope,
                                    screen.rewind_retry,
                                )
                                .map_err(TuiError::Agent)?;
                            screen.operation = Some(super::text::REWINDING);
                        }
                        PendingMove::Branch(preview) => {
                            worker
                                .switch_branch(
                                    preview.selected.target,
                                    preview.selected.checkpoint.clone(),
                                    preview.scope,
                                    screen.rewind_retry,
                                )
                                .map_err(TuiError::Agent)?;
                            screen.operation = Some(super::text::MOVING);
                        }
                    }
                    processing_since = Some(Instant::now());
                } else if let Some(preview) = screen.pending_move.take() {
                    screen.notice(preview.cancelled());
                }
            }
            redraw = true;
        }
    }
    if let Err(failure) = worker.close() {
        error = Some(TuiError::Agent(failure));
    }
    // SIGHUP 等で端末が切れた後の EIO/EOF より、終了シグナルを優先する。
    if status == 130 || terminated.load(Ordering::Acquire) {
        return Ok(130);
    }
    match error {
        Some(error) => Err(error),
        None => Ok(status),
    }
}

/// 信頼の確認に示す事実。起動のときと画面の途中で同じ形にする。
pub struct TrustView<'a> {
    pub root: &'a Path,
    pub loads: &'a [&'a str],
    pub added: &'a [PathBuf],
}

/// 信頼の確認を画面に出し、答えを待つ。起動のときと画面の途中で同じ画面を使う。
/// 取り消しは信頼しない答えと同じに扱うので、呼び出し側は `None` を信頼しない側に倒す
/// （設計書 03-01「Project trust」）。
pub fn ask_trust(
    screen: &mut Screen,
    input: &mut dyn InputSource,
    output: &mut dyn Write,
    terminated: &AtomicBool,
    cursor_position: impl FnMut(u16),
    view: TrustView<'_>,
) -> io::Result<Option<super::TrustChoice>> {
    screen.open_trust(view.root, view.loads, view.added);
    let _answered = confirm(screen, input, output, terminated, cursor_position)?;
    Ok(screen.take_trust_result())
}

/// 再開と巻き戻しに共通の確認の待ち方。端末の待ち行列も同じ順序で捨てる。
pub fn confirm(
    screen: &mut Screen,
    input: &mut dyn InputSource,
    mut output: &mut dyn Write,
    terminated: &AtomicBool,
    mut cursor_position: impl FnMut(u16),
) -> io::Result<bool> {
    let started = Instant::now();
    let mut pending = Vec::new();
    loop {
        if terminated.load(Ordering::Acquire) || input.termination_count()? > 0 {
            terminated.store(true, Ordering::Release);
            screen.cancel_confirmation();
            return Ok(false);
        }
        screen.draw(&mut output, None)?;
        let shown = Instant::now();
        cursor_position(screen.rows_below_cursor());
        if screen.presented(shown) {
            pending.extend(input.discard_pending()?);
        }
        if let Some(result) = screen.take_confirmation_result() {
            return Ok(result);
        }
        let events = if pending.is_empty() {
            input.poll_timed(Duration::from_millis(33))?
        } else {
            std::mem::take(&mut pending)
        };
        for (event, read_at) in events {
            match screen.input_at(
                event,
                read_at,
                read_at.saturating_duration_since(started),
                false,
            ) {
                Action::Cancel | Action::Quit => {
                    terminated.store(true, Ordering::Release);
                    screen.cancel_confirmation();
                    return Ok(false);
                }
                Action::None
                | Action::Command(_)
                | Action::Submit(_)
                | Action::Steer(_)
                | Action::FollowUp(_)
                | Action::CancelStep => {}
            }
        }
    }
}

/// `/init` の依頼。制限モードと、`AGENTS.md` がすでにあるときは送らない
/// （設計書 05-02「Commands starting with `/`」）。
fn init_request(status: &crate::agent::AgentStatus) -> Result<String, String> {
    if status.mode == crate::config::Mode::Restricted {
        return Err(super::text::INIT_RESTRICTED.to_owned());
    }
    let path = status.project.join("AGENTS.md");
    if std::fs::symlink_metadata(&path).is_ok() {
        return Err(super::text::init_exists(&path));
    }
    Ok(include_str!("../../../prompts/init.md").to_owned())
}

/// 今の枝を Markdown にして、まだないファイルに書く（設計書 01-05「Conversation export」）。
/// 相対のパスはプロジェクトのディレクトリから数える。既にあるファイルは上書きしない。
fn export(
    directory: &std::path::Path,
    status: &crate::agent::AgentStatus,
    path: Option<&str>,
) -> Result<std::path::PathBuf, String> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt;
    let markdown = crate::session::export_markdown(directory).map_err(|error| error.to_string())?;
    let target = match path {
        Some(path) => status.project.join(path),
        None => status
            .project
            .join(format!("benitoiteh-{}.md", status.session_id)),
    };
    // 読んだファイルの中身を含みうるので、利用者だけが読める権限で作る。
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&target)
        .map_err(|error| format!("{}: {error}", target.display()))?;
    file.write_all(markdown.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|error| format!("{}: {error}", target.display()))?;
    Ok(target)
}

/// 下書きの大きさの上限。
const DRAFT_LIMIT: u64 = 1024 * 1024;

/// 入力欄を外部のエディタで書く。下書きはサンドボックスから読めない入力の履歴の
/// ディレクトリに、利用者だけが読める権限で置き、終えたら消す（設計書 05-02「Input handling」）。
/// 理由: 一時ディレクトリに置くと、サンドボックスの中のコマンドが下書きを読み書きできる。
fn edit(
    screen: &mut Screen,
    input: &mut impl InputSource,
    output: &mut impl Write,
) -> Result<(), String> {
    use std::io::Read as _;
    use std::os::unix::fs::OpenOptionsExt;
    let Some((program, arguments)) = screen.editor.clone().and_then(|command| {
        command
            .split_first()
            .map(|(program, arguments)| (program.clone(), arguments.to_vec()))
    }) else {
        return Err(super::text::EDITOR_UNSET.to_owned());
    };
    let Some(directory) = screen.private_dir.clone() else {
        return Err(super::text::EDITOR_UNAVAILABLE.to_owned());
    };
    let mut random = [0_u8; 8];
    getrandom::fill(&mut random).map_err(|error| error.to_string())?;
    let path = directory.join(format!(".draft-{:016x}.md", u64::from_be_bytes(random)));
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .and_then(|mut file| file.write_all(screen.input.text.as_bytes()))
        .map_err(|error| super::text::editor_failed(&error.to_string()))?;
    let result = (|| -> Result<String, String> {
        screen
            .detach(output)
            .and_then(|()| output.write_all(&super::restoration(0)?))
            .and_then(|()| output.flush())
            .map_err(|error| super::text::editor_failed(&error.to_string()))?;
        let keys = screen.provider_keys.clone();
        let finished = input.suspend(&mut || {
            let mut command = std::process::Command::new(&program);
            // エディタはサンドボックスの外で動くので、提供者のキーを渡さない（設計書 05-02「Input handling」）。
            for name in &keys {
                command.env_remove(name);
            }
            command.args(&arguments).arg(&path);
            crate::sandbox::spawn::status(&mut command).map(|status| status.success())
        });
        // 端末を取り戻したら、入力の拡張を有効にし直す。
        super::control::setup(output)
            .map_err(|error| super::text::editor_failed(&error.to_string()))?;
        match finished {
            Ok(true) => {}
            Ok(false) => return Err(super::text::EDITOR_EXITED.to_owned()),
            Err(error) => return Err(super::text::editor_failed(&error.to_string())),
        }
        let mut contents = String::new();
        std::fs::File::open(&path)
            .and_then(|file| {
                file.take(DRAFT_LIMIT.saturating_add(1))
                    .read_to_string(&mut contents)
            })
            .map_err(|error| super::text::editor_failed(&error.to_string()))?;
        if u64::try_from(contents.len()).unwrap_or(u64::MAX) > DRAFT_LIMIT {
            return Err(super::text::EDITOR_TOO_LARGE.to_owned());
        }
        // エディタが足す最後の改行は、送る文に含めない。
        if contents.ends_with('\n') {
            contents.pop();
        }
        Ok(contents)
    })();
    let _removed = std::fs::remove_file(&path);
    screen.input.replace(result?);
    Ok(())
}
