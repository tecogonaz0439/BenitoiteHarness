//! コマンドは画面の入力からだけ働き、確認・記録・セッションに接続する（実装プラン P4-08）。

use super::*;
#[path = "../support/rewind.rs"]
#[allow(dead_code)]
mod rewind_fixture;
use benitoiteh::ui::tui::{Action, Command, NewSession};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::Write;
use std::rc::Rc;

fn key(code: KeyCode, modifiers: KeyModifiers) -> Event {
    Event::Key(KeyEvent::new(code, modifiers))
}
fn send(text: &str) -> Vec<Event> {
    vec![
        Event::Paste(text.into()),
        key(KeyCode::Enter, KeyModifiers::NONE),
    ]
}
fn submit(screen: &mut Screen, text: &str, running: bool, alt: bool) -> Action {
    screen.input(Event::Paste(text.into()), Duration::ZERO, running);
    screen.input(
        key(
            KeyCode::Enter,
            if alt {
                KeyModifiers::ALT
            } else {
                KeyModifiers::NONE
            },
        ),
        Duration::ZERO,
        running,
    )
}

// 関門: OS のパスとコマンドの混同、空白の除去、操縦・後続の異なる解釈を、入力の口で守る。
#[test]
fn command_grammar_busy_rules_and_literal_slashes_apply_only_at_submission() -> TestResult {
    for (raw, expected) in [
        ("/help", Action::Command(Command::Help)),
        ("/status \n\t", Action::Command(Command::Status)),
        ("/rewind", Action::Command(Command::Rewind)),
        ("/tree", Action::Command(Command::Tree)),
        ("/new", Action::Command(Command::New)),
        (
            "/fork",
            Action::Command(Command::Fork(benitoiteh::session::ForkTarget::Current)),
        ),
        ("/fork before", Action::Command(Command::ForkBefore)),
        ("/fork x", Action::None),
        ("/init", Action::Command(Command::Init)),
        ("/model", Action::Command(Command::Model(None))),
        (
            "/model other-model",
            Action::Command(Command::Model(Some(("other-model".into(), None)))),
        ),
        (
            "/model other-model  low ",
            Action::Command(Command::Model(Some((
                "other-model".into(),
                Some("low".into()),
            )))),
        ),
        ("/model a b c", Action::None),
        ("/quit", Action::Quit),
        (
            "/compact keep names\nand paths",
            Action::Command(Command::Compact(Some("keep names\nand paths".into()))),
        ),
        ("/Help", Action::Submit("/Help".into())),
        ("/usr/bin/env", Action::Submit("/usr/bin/env".into())),
        (" /quit", Action::Submit(" /quit".into())),
        ("//new", Action::Submit("/new".into())),
        ("/", Action::None),
        ("/unknown argument", Action::None),
    ] {
        let mut screen = Screen::new((120, 24), status());
        assert_eq!(submit(&mut screen, raw, false, false), expected, "{raw:?}");
    }
    for command in [
        "/help", "/status", "/rewind", "/tree", "/new", "/quit", "/init",
    ] {
        let mut screen = Screen::new((120, 24), status());
        assert_eq!(
            submit(&mut screen, &format!("{command} unwanted"), false, false),
            Action::None
        );
        let mut bytes = Vec::new();
        screen.draw(&mut bytes, None)?;
        assert!(safe_output(&bytes)?.contains("does not accept arguments"));
    }
    for raw in [
        "/help",
        "/status",
        "/compact",
        "/rewind",
        "/tree",
        "/fork",
        "/fork before",
        "/new",
        "/quit",
        "/usr/bin/env",
    ] {
        let mut screen = Screen::new((120, 24), status());
        assert_eq!(submit(&mut screen, raw, true, true), Action::None, "{raw}");
    }
    for raw in [
        "/help",
        "/compact",
        "/new",
        "/rewind",
        "/tree",
        "/fork",
        "/fork before",
        "/unknown",
        "/",
    ] {
        let mut screen = Screen::new((120, 24), status());
        assert_eq!(submit(&mut screen, raw, true, false), Action::None);
    }
    let mut screen = Screen::new((120, 24), status());
    assert_eq!(submit(&mut screen, "/quit", true, false), Action::Quit);
    for (running, alt, expected) in [
        (false, false, Action::Submit("/new".into())),
        (true, false, Action::Steer("/new".into())),
        (true, true, Action::FollowUp("/new".into())),
    ] {
        let mut screen = Screen::new((120, 24), status());
        assert_eq!(submit(&mut screen, "//new", running, alt), expected);
        screen.input(key(KeyCode::Up, KeyModifiers::NONE), Duration::ZERO, false);
        assert_eq!(
            screen.input(
                key(KeyCode::Enter, KeyModifiers::NONE),
                Duration::ZERO,
                false
            ),
            Action::Submit("/new".into())
        );
    }
    Ok(())
}

#[derive(Clone, Default)]
struct Output(Rc<RefCell<Vec<u8>>>);
impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
struct Driver {
    output: Output,
    steps: VecDeque<(String, Vec<Event>)>,
    consumed: usize,
    started: Instant,
}
impl Driver {
    fn new(output: Output, steps: Vec<(&str, Vec<Event>)>) -> Self {
        Self {
            output,
            steps: steps
                .into_iter()
                .map(|(marker, events)| (marker.into(), events))
                .collect(),
            consumed: 0,
            started: Instant::now(),
        }
    }
}
impl InputSource for Driver {
    fn poll(&mut self, _: Duration) -> io::Result<Vec<Event>> {
        if self.started.elapsed() > Duration::from_secs(8) {
            return Err(io::Error::other(format!(
                "UI deadline: {:?}\n{}",
                self.steps.front(),
                String::from_utf8_lossy(&self.output.0.borrow())
            )));
        }
        thread::sleep(Duration::from_millis(1));
        let visible = safe_output(&self.output.0.borrow())
            .map_err(|error| io::Error::other(error.to_string()))?;
        if let Some((_, events)) = self.steps.front()
            && events.iter().any(|event| matches!(event, Event::Paste(value) if value.starts_with('/') && value != "/quit")) {
            let bytes=self.output.0.borrow();
            let raw=String::from_utf8_lossy(&bytes);
            let frame=raw.rfind("\x1b[?2026h").and_then(|index|raw.get(index..)).unwrap_or_default();
            if Regex::new(r" \| [0-9]+s \|").map_err(io::Error::other)?.is_match(frame) { return Ok(Vec::new()); }
        }
        if let Some((marker, _)) = self.steps.front()
            && let Some(offset) = visible
                .get(self.consumed..)
                .unwrap_or_default()
                .find(marker)
        {
            self.consumed = self
                .consumed
                .saturating_add(offset)
                .saturating_add(marker.len());
            return Ok(self
                .steps
                .pop_front()
                .map(|(_, events)| events)
                .unwrap_or_default());
        }
        Ok(Vec::new())
    }
    fn poll_timed(&mut self, wait: Duration) -> io::Result<Vec<(Event, Instant)>> {
        // 実際の待ちを不要にし、表示直後の拒否は別の時刻表のテストで守る。
        Ok(self
            .poll(wait)?
            .into_iter()
            .map(|event| {
                let now = Instant::now();
                (
                    event,
                    now.checked_add(Duration::from_secs(1)).unwrap_or(now),
                )
            })
            .collect())
    }
    fn discard_pending(&mut self) -> io::Result<Vec<(Event, Instant)>> {
        Ok(Vec::new())
    }
}

// 関門: 出力を入力へ戻す退行を、本物の Agent と端末の境界で検出する。
#[test]
fn llm_slash_text_never_executes_commands_and_empty_rewind_is_reported() -> TestResult {
    let mut server = MockProvider::start(vec![ResponseScript::sse(response(
        json!({"content":"/new\n/rewind\n/quit\nLLM done"}),
        "stop",
    ))])?;
    let f = Fixture::new()?;
    let (worker, directory) = f.worker(&server)?;
    let mut screen = Screen::new((160, 30), status());
    let mut output = Output::default();
    let mut input = Driver::new(
        output.clone(),
        vec![
            ("", send("/rewind")),
            ("No checkpoints available.", send("/help")),
            (
                "Show commands and input controls.",
                send("ordinary request"),
            ),
            ("LLM done", send("/status")),
            ("Skipped project instructions:", send("/quit")),
        ],
    );
    let mut called = false;
    assert_eq!(
        run(
            &mut screen,
            worker,
            &mut input,
            &mut output,
            &AtomicBool::new(false),
            |_| {},
            &mut |_, _, _, _, _, _| {
                called = true;
                Err("should not prepare".into())
            }
        )?,
        0
    );
    assert!(!called);
    assert_eq!(server.requests()?.len(), 1);
    let visible = safe_output(&output.0.borrow())?;
    assert!(visible.contains(&format!(
        "Session: {}",
        directory.file_name().ok_or("id")?.to_string_lossy()
    )));
    assert!(!visible.contains("Starting a new session"));
    server.shutdown()?;
    Ok(())
}

fn usage_response(text: &str, input: u64, output: u64) -> ResponseScript {
    ResponseScript::sse(format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        json!({"choices":[{"delta":{"content":text},"finish_reason":"stop"}]}),
        json!({"choices":[],"usage":{"prompt_tokens":input,"completion_tokens":output}})
    ))
}

// 関門: UI が圧縮の使用量・記録を忘れる退行と、複数行の指示を失う退行を通信と記録で守る。
#[test]
fn manual_compaction_records_each_attempt_and_status_adds_run_and_compaction_usage() -> TestResult {
    let mut server = MockProvider::start(vec![
        usage_response("answer", 10, 2),
        usage_response("summary", 20, 3),
    ])?;
    let f = Fixture::new()?;
    let (worker, directory) = f.worker(&server)?;
    let mut screen = Screen::new((160, 40), status());
    let mut output = Output::default();
    let mut input = Driver::new(
        output.clone(),
        vec![
            ("", send("/compact")),
            ("nothing to compact", send("request")),
            ("answer", send("/compact keep exact\npaths and names")),
            ("items kept.", send("/status")),
            ("Skipped project instructions:", send("/quit")),
        ],
    );
    run(
        &mut screen,
        worker,
        &mut input,
        &mut output,
        &AtomicBool::new(false),
        |_| {},
        &mut |_, _, _, _, _, _| Err("unexpected new".into()),
    )?;
    let records = read_records(&directory)?;
    let summaries: Vec<_> = records
        .iter()
        .filter_map(|record| {
            if let Record::Summary { summary } = record {
                Some(summary)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(summaries.len(), 3);
    assert_eq!(
        summaries
            .iter()
            .map(|summary| summary.compactions)
            .sum::<u64>(),
        1
    );
    assert!(
        safe_output(&output.0.borrow())?
            .contains("input 30, cache read 0, cache write 0, output 5")
    );
    let requests = server.requests()?;
    assert_eq!(requests.len(), 2);
    assert!(
        requests
            .last()
            .ok_or("summary request")?
            .body
            .to_string()
            .contains("keep exact\\npaths and names")
    );
    server.shutdown()?;
    Ok(())
}

// 関門: 準備失敗で古い会話を捨てる退行と、終了記録・破棄より先に新しい Agent を動かす退行を守る。
#[test]
fn new_session_prepares_first_ends_and_drops_old_agent_and_preserves_session_on_failure()
-> TestResult {
    let mut server = MockProvider::start(Vec::new())?;
    let f = Fixture::new()?;
    let old = f.new_session(&server)?;
    let old_directory = old.session.directory().to_owned();
    let old_temp = old.session.temporary_dir().to_owned();
    let old_id = old.session.id().to_string();
    let worker = Worker::start(old.agent, old.session)?;
    let mut screen = Screen::new((160, 40), status());
    let mut output = Output::default();
    let mut input = Driver::new(
        output.clone(),
        vec![
            ("", send("/new")),
            ("preparation failed", send("/status")),
            ("Skipped project instructions:", send("/new")),
            ("New session started.", send("/status")),
            ("Skipped project instructions:", send("/quit")),
        ],
    );
    let mut attempts = 0;
    let mut new_id = String::new();
    let mut factory = |_: &mut benitoiteh::ui::tui::Screen,
                       _: &mut dyn benitoiteh::ui::tui::InputSource,
                       _: &mut dyn std::io::Write,
                       current: &benitoiteh::agent::AgentStatus,
                       _: &Session,
                       _: Option<benitoiteh::session::ForkTarget>|
     -> Result<NewSession, String> {
        attempts += 1;
        assert_eq!(current.session_id, old_id);
        assert!(old_temp.exists());
        if attempts == 1 {
            return Err("preparation failed".into());
        }
        let mut new = f.new_session(&server).map_err(|error| error.to_string())?;
        new_id = new.session.id().to_string();
        let directory = old_directory.clone();
        let temporary = old_temp.clone();
        new.diagnostics.push("New session started.".into());
        Ok(new.on_start(move || {
            assert!(!temporary.exists());
            assert!(matches!(read_records(&directory).ok().and_then(|records|records.last().cloned()),Some(Record::SessionEnd{outcome,reason}) if outcome=="completed" && reason=="New session started."));
        }))
    };
    assert_eq!(
        run(
            &mut screen,
            worker,
            &mut input,
            &mut output,
            &AtomicBool::new(false),
            |_| {},
            &mut factory
        )?,
        0
    );
    assert_eq!(attempts, 2);
    assert_ne!(old_id, new_id);
    let visible = safe_output(&output.0.borrow())?;
    assert!(visible.contains(&format!("Session: {old_id}")));
    assert!(visible.contains(&format!("Session: {new_id}")));
    assert!(server.requests()?.is_empty());
    server.shutdown()?;
    Ok(())
}

// 状態の行が出ただけでは HTTP の送信完了は保証されない。途中の接続切断を
// 模擬サーバーの壊れた要求と混同しないよう、要求の受信を待ってから取り消す。
struct CancelAfterRequest<'a> {
    driver: Driver,
    server: &'a MockProvider,
    pending: Vec<Event>,
}
impl InputSource for CancelAfterRequest<'_> {
    fn poll(&mut self, wait: Duration) -> io::Result<Vec<Event>> {
        if !self.pending.is_empty() {
            if self.server.requests()?.len() >= 2 {
                return Ok(std::mem::take(&mut self.pending));
            }
            if self.driver.started.elapsed() > Duration::from_secs(8) {
                return Err(io::ErrorKind::TimedOut.into());
            }
            thread::sleep(Duration::from_millis(1));
            return Ok(Vec::new());
        }
        let events = self.driver.poll(wait)?;
        if events.iter().any(|event| matches!(event, Event::Key(key) if key.code == KeyCode::Esc || key.modifiers.contains(KeyModifiers::CONTROL))) {
            self.pending = events;
            return Ok(Vec::new());
        }
        Ok(events)
    }
    fn discard_pending(&mut self) -> io::Result<Vec<(Event, Instant)>> {
        Ok(Vec::new())
    }
}

// 関門: 一度の ESC を圧縮へ渡し忘れる退行と、失敗時の Summary の欠落を公開の入力で守る。
#[test]
fn manual_compaction_cancels_with_escape_or_interrupt_and_failed_attempts_are_recorded()
-> TestResult {
    for event in [
        key(KeyCode::Esc, KeyModifiers::NONE),
        key(KeyCode::Char('c'), KeyModifiers::CONTROL),
    ] {
        let mut blocked = usage_response("never", 0, 0);
        blocked.delivery = Delivery::HeadersOnly;
        let mut server = MockProvider::start(vec![usage_response("answer", 1, 1), blocked])?;
        let f = Fixture::new()?;
        let (worker, directory) = f.worker(&server)?;
        let mut screen = Screen::new((120, 30), status());
        let mut output = Output::default();
        let input = Driver::new(
            output.clone(),
            vec![
                ("", send("request")),
                ("answer", send("/compact")),
                ("Compacting...", vec![event]),
                ("Compaction cancelled:", send("/quit")),
            ],
        );
        let mut input = CancelAfterRequest {
            driver: input,
            server: &server,
            pending: Vec::new(),
        };
        run(
            &mut screen,
            worker,
            &mut input,
            &mut output,
            &AtomicBool::new(false),
            |_| {},
            &mut |_, _, _, _, _, _| Err("unexpected new".into()),
        )?;
        let records = read_records(&directory)?;
        let summaries: Vec<_> = records
            .iter()
            .filter_map(|record| {
                if let Record::Summary { summary } = record {
                    Some(summary)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(summaries.len(), 2);
        assert_eq!(
            summaries
                .iter()
                .map(|summary| summary.compactions)
                .sum::<u64>(),
            0
        );
        server.shutdown()?;
    }
    let mut server = MockProvider::start(vec![
        usage_response("answer", 1, 1),
        usage_response("", 2, 0),
        usage_response("", 3, 0),
    ])?;
    let f = Fixture::new()?;
    let (worker, directory) = f.worker(&server)?;
    let mut screen = Screen::new((120, 30), status());
    let mut output = Output::default();
    let mut input = Driver::new(
        output.clone(),
        vec![
            ("", send("request")),
            ("answer", send("/compact")),
            ("Compaction failed:", send("/quit")),
        ],
    );
    run(
        &mut screen,
        worker,
        &mut input,
        &mut output,
        &AtomicBool::new(false),
        |_| {},
        &mut |_, _, _, _, _, _| Err("unexpected new".into()),
    )?;
    let records = read_records(&directory)?;
    assert_eq!(
        records
            .iter()
            .filter(|record| matches!(record, Record::Summary { .. }))
            .count(),
        2
    );
    assert!(
        !records
            .iter()
            .any(|record| matches!(record,Record::Summary{summary} if summary.compactions>0))
    );
    server.shutdown()?;
    Ok(())
}

// 関門: 選択と確認を表示するだけで実際にはファイル・会話を戻さない接続の退行を守る。
#[test]
fn rewind_restores_files_and_conversation_after_explicit_selection_and_confirmation() -> TestResult
{
    use rewind_fixture as fixture;
    use std::sync::{Arc, mpsc};
    let mut server = MockProvider::start(vec![
        fixture::response(&[("write", json!({"path":"a.txt","content":"before"}))]),
        fixture::response(&[]),
        fixture::response(&[("read", json!({"path":"a.txt"}))]),
        fixture::response(&[(
            "edit",
            json!({"path":"a.txt","old_string":"before","new_string":"after"}),
        )]),
        fixture::response(&[]),
        usage_response("after rewind", 1, 1),
    ])?;
    let f = fixture::Fixture::new()?;
    let mut agent = f.agent(&server)?;
    for request in ["first request", "/second \u{3164} request"] {
        let (tx, _rx) = mpsc::sync_channel(1024);
        agent.run(request.into(), Arc::new(AtomicBool::new(false)), tx)?;
    }
    assert_eq!(fs::read_to_string(f.project.join("a.txt"))?, "after");
    let points = agent.checkpoints()?;
    let request_point = points
        .iter()
        .rev()
        .find(|point| point.checkpoint.reason == benitoiteh::rewind::CheckpointReason::Request)
        .ok_or("request checkpoint")?;
    assert_eq!(
        request_point.request.as_deref(),
        Some("/second \u{3164} request")
    );
    let worker = Worker::start(agent, f.session.clone())?;
    let mut screen = Screen::new((200, 40), status());
    let mut output = Output::default();
    let mut input = Driver::new(
        output.clone(),
        vec![
            ("", send("/rewind")),
            (
                "Select a checkpoint",
                vec![
                    key(KeyCode::Down, KeyModifiers::NONE),
                    key(KeyCode::Enter, KeyModifiers::NONE),
                ],
            ),
            (
                "Select rewind scope",
                vec![key(KeyCode::Enter, KeyModifiers::NONE)],
            ),
            (
                "[y] rewind",
                vec![key(KeyCode::Char('n'), KeyModifiers::NONE)],
            ),
            ("Rewind cancelled.", send("/rewind")),
            (
                "Select a checkpoint",
                vec![
                    key(KeyCode::Down, KeyModifiers::NONE),
                    key(KeyCode::Enter, KeyModifiers::NONE),
                ],
            ),
            (
                "Select rewind scope",
                vec![key(KeyCode::Enter, KeyModifiers::NONE)],
            ),
            (
                "[y] rewind",
                vec![key(KeyCode::Char('y'), KeyModifiers::NONE)],
            ),
            ("Rewind completed:", send("third request")),
            ("after rewind", send("/quit")),
        ],
    );
    run(
        &mut screen,
        worker,
        &mut input,
        &mut output,
        &AtomicBool::new(false),
        |_| {},
        &mut |_, _, _, _, _, _| Err("unexpected new".into()),
    )?;
    assert_eq!(fs::read_to_string(f.project.join("a.txt"))?, "before");
    let visible = safe_output(&output.0.borrow())?;
    assert!(visible.contains("second \\u{3164} request"));
    assert!(visible.contains("1 restored, 0 removed, 0 created"));
    assert!(visible.contains("Request restored to the input. Press Ctrl+C to clear it."));
    let requests = server.requests()?;
    let last = requests
        .last()
        .ok_or("after rewind request")?
        .body
        .to_string();
    assert!(last.contains("first request"));
    assert!(last.contains("third request"));
    assert!(last.contains("/second \u{3164} requestthird request"));
    assert_eq!(
        read_records(f.session.directory())?
            .iter()
            .filter(|record| matches!(record, Record::Branch { .. }))
            .count(),
        1
    );
    server.shutdown()?;
    Ok(())
}

// 関門: 木の画面が選んだ枝・範囲を働き手へ渡し、確認後の会話・ファイル・入力を
// 変える契約を守る。/rewind のテストでは先端への移動と木の初期カーソルを守れない。
#[test]
fn tree_moves_before_requests_and_to_tips_with_confirmation_and_restored_input() -> TestResult {
    use benitoiteh::agent::BranchTarget;
    use benitoiteh::rewind::RewindScope;
    use std::sync::{Arc, mpsc};
    let f = rewind_fixture::Fixture::new()?;
    fs::write(f.project.join("a.txt"), "initial")?;
    let mut server = MockProvider::start(vec![
        usage_response("shared answer", 1, 1),
        rewind_fixture::response(&[("read", json!({"path":"a.txt"}))]),
        rewind_fixture::response(&[("write", json!({"path":"a.txt","content":"left file"}))]),
        usage_response("left answer", 1, 1),
        rewind_fixture::response(&[("bash", json!({"command":"printf branch-effect"}))]),
        usage_response("right answer", 1, 1),
        usage_response("continued left", 1, 1),
        usage_response("tip continuation", 1, 1),
    ])?;
    let mut agent = f.agent(&server)?;
    let request = "/left request\nsecond \u{3164} line";
    for request in ["shared request", request] {
        let (tx, _rx) = mpsc::sync_channel(1024);
        agent.run(request.into(), Arc::new(AtomicBool::new(false)), tx)?;
    }
    let left = agent
        .branch_targets()?
        .into_iter()
        .find(|info| info.request.as_deref() == Some(request))
        .ok_or("left request")?;
    let (tx, _rx) = mpsc::sync_channel(1024);
    agent.switch_branch(
        left.target,
        agent
            .branch_preview(left.target, RewindScope::Conversation)?
            .selected
            .checkpoint
            .as_deref(),
        RewindScope::Conversation,
        false,
        tx,
    )?;
    let (tx, _rx) = mpsc::sync_channel(1024);
    agent.run("right request".into(), Arc::new(AtomicBool::new(false)), tx)?;
    fs::write(f.project.join("a.txt"), "right file")?;
    let initial_branches = read_records(f.session.directory())?
        .iter()
        .filter(|record| matches!(record, Record::Branch { .. }))
        .count();
    let worker = Worker::start(agent, f.session.clone())?;
    let mut screen = Screen::new((220, 60), status());
    let mut output = Output::default();
    let enter = || key(KeyCode::Enter, KeyModifiers::NONE);
    let up = || key(KeyCode::Up, KeyModifiers::NONE);
    let mut input = Driver::new(
        output.clone(),
        vec![
            ("", send("/tree")),
            // 初期位置は right の先端。ESC と現在地の Enter は移動を記録しない。
            (
                "Select a branch or request",
                vec![key(KeyCode::Esc, KeyModifiers::NONE)],
            ),
            ("Branch move cancelled.", send("/tree")),
            (
                "Select a branch or request",
                [vec![enter()], send("/tree")].concat(),
            ),
            // right の先端 → right の依頼 → left の先端 → left の依頼。
            (
                "Select a branch or request",
                vec![up(), up(), up(), enter()],
            ),
            ("Select branch move scope", vec![enter()]),
            (
                "[y] move",
                vec![key(KeyCode::Char('n'), KeyModifiers::NONE)],
            ),
            ("Branch move cancelled.", send("/tree")),
            (
                "Select a branch or request",
                vec![up(), up(), up(), enter()],
            ),
            ("Select branch move scope", vec![enter()]),
            (
                "[y] move",
                vec![key(KeyCode::Char('y'), KeyModifiers::NONE)],
            ),
            // 復元された入力の原文を送って、新しい枝を作る。
            ("Moved to the selected branch.", vec![enter()]),
            ("continued left", send("/tree")),
            // 再送した枝の先端 → 再送依頼 → right の先端 → right の依頼 → left の先端。
            (
                "Select a branch or request",
                vec![up(), up(), up(), up(), enter()],
            ),
            // 先端を離れた時点のファイルも戻す。
            ("Select branch move scope", vec![enter()]),
            (
                "[y] move",
                vec![key(KeyCode::Char('y'), KeyModifiers::NONE)],
            ),
            (
                "Moved to the selected branch.",
                send("continue selected tip"),
            ),
            ("tip continuation", send("/quit")),
        ],
    );
    run(
        &mut screen,
        worker,
        &mut input,
        &mut output,
        &AtomicBool::new(false),
        |_| {},
        &mut |_, _, _, _, _, _| Err("unexpected new".into()),
    )?;
    assert!(input.steps.is_empty());
    assert_eq!(
        fs::read_to_string(f.project.join("a.txt"))?,
        "left file",
        "{}",
        safe_output(&output.0.borrow())?
    );
    let visible = safe_output(&output.0.borrow())?;
    assert!(visible.contains("second \\u{3164} line"));
    assert!(visible.contains("[tip] [current]"));
    assert!(visible.contains("Operations that cannot be undone (including external effects):"));
    assert!(visible.contains("bash: printf branch-effect"));
    assert!(visible.contains("1 restored, 0 removed, 0 created"));
    assert!(visible.contains("Request restored to the input. Press Ctrl+C to clear it."));
    let requests = server.requests()?;
    let last = requests
        .iter()
        .rev()
        .nth(1)
        .ok_or("resent request")?
        .body
        .to_string();
    assert!(last.contains("shared request"));
    assert!(last.contains("/left request"));
    assert!(!last.contains("right request"));
    assert!(!last.contains("left answer"));
    let continuation = requests.last().ok_or("tip continuation")?.body.to_string();
    assert!(continuation.contains("left answer"));
    assert!(continuation.contains("continue selected tip"));
    assert!(!continuation.contains("right request"));
    assert!(!continuation.contains("continued left"));
    // // の戻し方を含め、改行・不可視文字のある原文をそのまま会話へ戻す。
    let state = benitoiteh::session::ResumeState::read(f.session.directory())?;
    assert!(state.conversation.items.iter().any(|item| matches!(item,
        benitoiteh::provider::Item::AssistantTurn(turn) if turn.parts.iter().any(|part| matches!(part,
            benitoiteh::provider::AssistantPart::Text(text) if text == "left answer")))));
    assert!(!state.conversation.items.iter().any(|item| matches!(item,
        benitoiteh::provider::Item::UserMessage(message) if message.parts.iter().any(|part| part.text == "right request"))));
    let records = read_records(f.session.directory())?;
    assert_eq!(
        records
            .iter()
            .filter(|record| matches!(record, Record::Branch { .. }))
            .count(),
        initial_branches + 2
    );
    let left_node = match left.target {
        BranchTarget::BeforeRequest(node) => node,
        _ => return Err("request target".into()),
    };
    assert!(
        records
            .iter()
            .filter(|record| benitoiteh::session::request_text(record).as_deref() == Some(request))
            .count()
            == 2
    );
    assert_ne!(state.tree.tip, Some(left_node));
    server.shutdown()?;
    Ok(())
}

// 関門: 節点のないセッションで選択を開いて入力を塞ぐ退行を、画面の入口で捕まえる。
#[test]
fn empty_tree_reports_empty_and_help_lists_tree() -> TestResult {
    let mut server = MockProvider::start(vec![])?;
    let f = Fixture::new()?;
    let (worker, directory) = f.worker(&server)?;
    let mut screen = Screen::new((160, 30), status());
    let mut output = Output::default();
    let mut input = Driver::new(
        output.clone(),
        vec![
            ("", send("/tree")),
            ("The session tree is empty.", send("/help")),
            (
                "/tree                  Show the session tree",
                send("/quit"),
            ),
        ],
    );
    run(
        &mut screen,
        worker,
        &mut input,
        &mut output,
        &AtomicBool::new(false),
        |_| {},
        &mut |_, _, _, _, _, _| Err("unexpected new".into()),
    )?;
    assert!(input.steps.is_empty());
    assert!(server.requests()?.is_empty());
    assert!(
        !read_records(&directory)?
            .iter()
            .any(|record| matches!(record, Record::Branch { .. }))
    );
    server.shutdown()?;
    Ok(())
}

// 関門: 不完全の理由を通知イベントに依存して失う退行と、y だけで不完全な backup を許す退行を守る。
#[test]
fn incomplete_before_rewind_requires_f_and_reports_the_error_reasons() -> TestResult {
    use rewind_fixture as fixture;
    for branch in [false, true] {
        let mut server = MockProvider::start(vec![
            fixture::response(&[("read", json!({"path":"a.txt"}))]),
            fixture::response(&[]),
        ])?;
        let f = fixture::Fixture::new()?;
        fs::write(f.project.join("a.txt"), "saved")?;
        let mut agent = f.agent(&server)?;
        fixture::run(&mut agent)?;
        fs::write(f.project.join("a.txt"), "changed")?;
        f.session
            .configure_budget(&benitoiteh::session::StorageUsage {
                current_outputs: 1024 * 1024 * 1024,
                ..Default::default()
            });
        let worker = Worker::start(agent, f.session.clone())?;
        let mut screen = Screen::new((200, 50), status());
        let mut output = Output::default();
        let mut input = Driver::new(
            output.clone(),
            vec![
                ("", send(if branch { "/tree" } else { "/rewind" })),
                (
                    if branch {
                        "Select a branch or request"
                    } else {
                        "Select a checkpoint"
                    },
                    if branch {
                        vec![
                            key(KeyCode::Up, KeyModifiers::NONE),
                            key(KeyCode::Enter, KeyModifiers::NONE),
                        ]
                    } else {
                        vec![key(KeyCode::Enter, KeyModifiers::NONE)]
                    },
                ),
                (
                    if branch {
                        "Select branch move scope"
                    } else {
                        "Select rewind scope"
                    },
                    vec![key(KeyCode::Enter, KeyModifiers::NONE)],
                ),
                (
                    if branch { "[y] move" } else { "[y] rewind" },
                    vec![key(KeyCode::Char('y'), KeyModifiers::NONE)],
                ),
                (
                    if branch {
                        "[f] move anyway"
                    } else {
                        "[f] rewind anyway"
                    },
                    vec![
                        key(KeyCode::Char('y'), KeyModifiers::NONE),
                        key(KeyCode::Char('f'), KeyModifiers::NONE),
                    ],
                ),
                (
                    if branch {
                        "Moved to the selected branch."
                    } else {
                        "Rewind completed:"
                    },
                    [
                        vec![key(KeyCode::Char('c'), KeyModifiers::CONTROL)],
                        send("/quit"),
                    ]
                    .concat(),
                ),
            ],
        );
        run(
            &mut screen,
            worker,
            &mut input,
            &mut output,
            &AtomicBool::new(false),
            |_| {},
            &mut |_, _, _, _, _, _| Err("unexpected new".into()),
        )?;
        assert_eq!(fs::read_to_string(f.project.join("a.txt"))?, "saved");
        let records = read_records(f.session.directory())?;
        let backups: Vec<_> = records
            .iter()
            .filter_map(|record| {
                if let Record::Checkpoint(point) = record {
                    (point.reason == benitoiteh::rewind::CheckpointReason::BeforeRewind)
                        .then_some(point)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(backups.len(), 2);
        let visible = safe_output(&output.0.borrow())?;
        assert!(visible.contains("Reasons the backup is incomplete:"));
        assert!(
            backups
                .first()
                .ok_or("backup")?
                .incomplete
                .iter()
                .all(|reason| visible.contains(reason))
        );
        server.shutdown()?;
    }
    Ok(())
}

fn untrusted(mut new: NewSession) -> NewSession {
    new.agent = new.agent.with_approvals(
        Box::new(benitoiteh::approval::NonInteractiveApprover),
        benitoiteh::approval::ApprovalPolicy {
            approval: benitoiteh::config::Approval::Untrusted,
            sandbox: benitoiteh::config::Sandbox::DangerFullAccess,
            sandboxed: false,
        },
    );
    new
}

// 関門: /new と /fork が許可の集合か読んだ版を移す退行を、確認の要求と実際の編集拒否で検出する。
#[test]
fn new_and_fork_do_not_carry_allowed_commands_domains_or_read_versions() -> TestResult {
    use rewind_fixture::response as tools;
    for fork in [false, true] {
        let command = json!({"command":"printf approved"});
        let domain = json!({"url":"https://mock.invalid/path"});
        let mut server = MockProvider::start(vec![
            tools(&[("web_fetch", domain.clone())]),
            tools(&[
                ("read", json!({"path":"a.bnt"})),
                ("bash", command.clone()),
                ("bash", command.clone()),
            ]),
            tools(&[]),
            tools(&[
                (
                    "edit",
                    json!({"path":"a.bnt","old_string":"before","new_string":"must not happen"}),
                ),
                ("bash", command),
                ("web_fetch", domain),
            ]),
            tools(&[]),
        ])?;
        let f = Fixture::new()?;
        let mut old = untrusted(f.new_session(&server)?);
        let directory = old.session.directory().to_owned();
        let (approver, approvals) = benitoiteh::approval::InteractiveApprover::channel();
        old.agent = old.agent.with_approver(Box::new(approver));
        let cancelled = std::sync::Arc::new(AtomicBool::new(false));
        // 許可の返事を届ける前に取り消す。順序を固定し、道具の名前解決へ進ませない。
        let report = thread::scope(|scope| -> Result<_, Box<dyn Error>> {
            let (events, _received) = std::sync::mpsc::sync_channel(1024);
            let running = scope.spawn(|| {
                old.agent.run(
                    "Remember domain".into(),
                    std::sync::Arc::clone(&cancelled),
                    events,
                )
            });
            let prompt = approvals.recv_timeout(Duration::from_secs(5))?;
            assert_eq!(prompt.request.kind, ApprovalKind::WebFetch);
            cancelled.store(true, Ordering::Release);
            prompt
                .reply
                .send(benitoiteh::approval::ApprovalAnswer::new(
                    benitoiteh::approval::ApprovalOutcome::ApprovedForSession,
                    None,
                ))?;
            Ok(running.join().map_err(|_| "agent thread")??)
        })?;
        assert_eq!(report.outcome, benitoiteh::agent::Outcome::Cancelled);
        assert!(read_records(&directory)?.iter().any(|record| matches!(record,
        Record::ToolResult { name, result, .. } if name == "web_fetch" && result.is_error && result.text.contains("cancelled")
    )));
        let worker = Worker::start(old.agent, old.session)?.with_approval_requests(approvals);
        let mut screen = Screen::new((240, 60), status());
        let mut output = Output::default();
        let mut input = Driver::new(
            output.clone(),
            vec![
                ("", send("first")),
                (
                    "[a] allow",
                    vec![key(KeyCode::Char('a'), KeyModifiers::NONE)],
                ),
                (
                    "The run completed.",
                    send(if fork { "/fork" } else { "/new" }),
                ),
                ("new ready", send("second")),
                (
                    "[a] allow",
                    vec![key(KeyCode::Char('n'), KeyModifiers::NONE)],
                ),
                (
                    "[s] allow",
                    vec![key(KeyCode::Char('n'), KeyModifiers::NONE)],
                ),
                ("The run completed.", send("/quit")),
            ],
        );
        let mut new_directory = PathBuf::new();
        run(
            &mut screen,
            worker,
            &mut input,
            &mut output,
            &AtomicBool::new(false),
            |_| {},
            &mut |_, _, _, current, source, target| {
                assert_eq!(target.is_some(), fork);
                let prepared = if let Some(target) = target {
                    let copied = source
                        .fork(&f.paths, &current.project, target)
                        .map_err(|e| e.to_string())?
                        .session;
                    f.session_in_mode(&server, current.mode, Some(copied))
                } else {
                    f.new_session(&server)
                };
                let mut new = untrusted(prepared.map_err(|error| error.to_string())?);
                new_directory = new.session.directory().to_owned();
                new.diagnostics.push("new ready".into());
                Ok(new)
            },
        )?;
        assert_eq!(fs::read_to_string(f.project.join("a.bnt"))?, "before\n");
        for path in [&directory, &new_directory] {
            let records = read_records(path)?;
            assert_eq!(
                records
                    .iter()
                    .filter(|record| matches!(
                        record,
                        Record::Approval {
                            phase: benitoiteh::session::ApprovalPhase::Request,
                            kind: Some(ApprovalKind::Command),
                            ..
                        }
                    ))
                    .count(),
                1
            );
            assert_eq!(
                records
                    .iter()
                    .filter(|record| matches!(
                        record,
                        Record::Approval {
                            phase: benitoiteh::session::ApprovalPhase::Request,
                            kind: Some(ApprovalKind::WebFetch),
                            ..
                        }
                    ))
                    .count(),
                1
            );
        }
        assert!(read_records(&new_directory)?.iter().any(|record|matches!(record,Record::ToolResult{name,result,..} if name=="edit" && result.is_error && result.text.contains("read"))));
        server.shutdown()?;
    }
    Ok(())
}

// 関門: y の直後のキーで許した巻き戻しを捨てる退行と、キーの二度目の Ctrl+C で途中終了する退行を守る。
#[test]
fn accepted_rewind_finishes_before_quit_and_repeated_keyboard_interrupts() -> TestResult {
    // 会話だけの移動も branch とバックアップの追記があり、取り消さない。
    for branch_scope in [None, Some(false), Some(true)] {
        let branch = branch_scope.is_some();
        let conversation_only = branch_scope == Some(true);
        let mut server = MockProvider::start(vec![
            rewind_fixture::response(&[("read", json!({"path":"a.txt"}))]),
            rewind_fixture::response(&[]),
        ])?;
        let f = rewind_fixture::Fixture::new()?;
        fs::write(f.project.join("a.txt"), "saved")?;
        let mut agent = f.agent(&server)?;
        rewind_fixture::run(&mut agent)?;
        fs::write(f.project.join("a.txt"), "changed")?;
        let worker = Worker::start(agent, f.session.clone())?;
        let mut screen = Screen::new((200, 40), status());
        let mut output = Output::default();
        let mut finish = vec![
            key(KeyCode::Char('y'), KeyModifiers::NONE),
            key(KeyCode::Char('c'), KeyModifiers::CONTROL),
            key(KeyCode::Char('c'), KeyModifiers::CONTROL),
        ];
        finish.extend(send("/quit"));
        finish.push(key(KeyCode::Char('c'), KeyModifiers::CONTROL));
        let mut input = Driver::new(
            output.clone(),
            vec![
                ("", send(if branch { "/tree" } else { "/rewind" })),
                (
                    if branch {
                        "Select a branch or request"
                    } else {
                        "Select a checkpoint"
                    },
                    if branch {
                        vec![
                            key(KeyCode::Up, KeyModifiers::NONE),
                            key(KeyCode::Enter, KeyModifiers::NONE),
                        ]
                    } else {
                        vec![key(KeyCode::Enter, KeyModifiers::NONE)]
                    },
                ),
                (
                    if branch {
                        "Select branch move scope"
                    } else {
                        "Select rewind scope"
                    },
                    if conversation_only {
                        vec![
                            key(KeyCode::Down, KeyModifiers::NONE),
                            key(KeyCode::Enter, KeyModifiers::NONE),
                        ]
                    } else {
                        vec![key(KeyCode::Enter, KeyModifiers::NONE)]
                    },
                ),
                (if branch { "[y] move" } else { "[y] rewind" }, finish),
            ],
        );
        assert_eq!(
            run(
                &mut screen,
                worker,
                &mut input,
                &mut output,
                &AtomicBool::new(false),
                |_| {},
                &mut |_, _, _, _, _, _| Err("unexpected new".into())
            )?,
            0
        );
        assert_eq!(
            fs::read_to_string(f.project.join("a.txt"))?,
            if conversation_only {
                "changed"
            } else {
                "saved"
            }
        );
        // 一つの入力の束の中で、y が巻き戻しを始め、続く Ctrl+C は巻き戻しの途中として扱われる
        // （巻き戻しの状態は束の後の受信で初めて戻る）。途中でなければ /quit の後の Ctrl+C で 130 を
        // 返すので、上の 0 が、取り消さずに待つ枝を通ったことを示す。待ちの文を描いたかは
        // 確かめない。理由: 小さな巻き戻しは次の画面を描く前に終わりえ、終わると文を消す。
        // 負荷をかけると 1,200 回のうち 838 回で描かれなかった（2026-11-03）。
        assert!(screen.checkpoint_before_rewind().is_none());
        assert!(
            read_records(f.session.directory())?
                .iter()
                .any(|record| matches!(record, Record::Branch { .. }))
        );
        server.shutdown()?;
    }
    Ok(())
}

// 関門: 取り消しで未送信の原文を失う退行と、//new を /new に戻してしまう退行を守る。
#[test]
fn cancellation_restores_literal_slashes_for_compaction_followups_and_run_inputs() -> TestResult {
    for (compact, followup) in [(true, true), (false, true), (false, false)] {
        let mut blocked = usage_response("never", 0, 0);
        blocked.delivery = Delivery::HeadersOnly;
        let mut server = MockProvider::start(vec![usage_response("answer", 1, 1), blocked])?;
        let f = Fixture::new()?;
        let (worker, _) = f.worker(&server)?;
        let mut screen = Screen::new((160, 40), status());
        let mut output = Output::default();
        let stopped = AtomicBool::new(false);
        struct Inputs<'a> {
            server: &'a MockProvider,
            output: Output,
            stopped: &'a AtomicBool,
            stage: usize,
            compact: bool,
            followup: bool,
            started: Instant,
        }
        impl InputSource for Inputs<'_> {
            fn poll(&mut self, _: Duration) -> io::Result<Vec<Event>> {
                if self.started.elapsed() > Duration::from_secs(8) {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                thread::sleep(Duration::from_millis(1));
                let visible = safe_output(&self.output.0.borrow())
                    .map_err(|e| io::Error::other(e.to_string()))?;
                match self.stage {
                    0 => {
                        self.stage = 1;
                        Ok(send("request"))
                    }
                    1 if visible.contains("answer") && {
                        let bytes = self.output.0.borrow();
                        let raw = String::from_utf8_lossy(&bytes);
                        let frame = raw
                            .rfind("\x1b[?2026h")
                            .and_then(|i| raw.get(i..))
                            .unwrap_or_default();
                        !Regex::new(r" \| [0-9]+s \|")
                            .map_err(io::Error::other)?
                            .is_match(frame)
                    } =>
                    {
                        self.stage = 2;
                        Ok(send(if self.compact {
                            "/compact"
                        } else {
                            "blocked request"
                        }))
                    }
                    2 if self.server.requests()?.len() >= 2 => {
                        self.stage = 3;
                        Ok(vec![
                            Event::Paste("//new".into()),
                            key(
                                KeyCode::Enter,
                                if self.followup {
                                    KeyModifiers::ALT
                                } else {
                                    KeyModifiers::NONE
                                },
                            ),
                            key(KeyCode::Char('c'), KeyModifiers::CONTROL),
                        ])
                    }
                    3 if visible.contains(if self.compact {
                        "Compaction cancelled:"
                    } else {
                        "The run was cancelled."
                    }) =>
                    {
                        self.stopped.store(true, Ordering::Release);
                        Ok(Vec::new())
                    }
                    _ => Ok(Vec::new()),
                }
            }
            fn discard_pending(&mut self) -> io::Result<Vec<(Event, Instant)>> {
                Ok(Vec::new())
            }
        }
        let mut input = Inputs {
            server: &server,
            output: output.clone(),
            stopped: &stopped,
            stage: 0,
            compact,
            followup,
            started: Instant::now(),
        };
        assert_eq!(
            run(
                &mut screen,
                worker,
                &mut input,
                &mut output,
                &stopped,
                |_| {},
                &mut |_, _, _, _, _, _| Err("unexpected new".into())
            )?,
            130
        );
        let mut final_frame = Vec::new();
        screen.draw(&mut final_frame, None)?;
        assert!(
            safe_output(&final_frame)?.contains("//new"),
            "compact={compact}, followup={followup}: {}",
            safe_output(&final_frame)?
        );
        assert_eq!(
            screen.input(
                key(KeyCode::Enter, KeyModifiers::NONE),
                Duration::ZERO,
                false
            ),
            Action::Submit("/new".into())
        );
        assert_eq!(server.requests()?.len(), 2);
        server.shutdown()?;
    }
    Ok(())
}

// 関門: 古い End を待つ間の終了が新しい Agent を起動する退行と、準備済みの記録を残す退行を守る。
#[test]
fn new_session_is_ended_without_activation_when_quit_or_signals_arrive_before_old_end() -> TestResult
{
    use std::cell::Cell;
    for signals in [0, 1, 2] {
        let mut server = MockProvider::start(Vec::new())?;
        let f = Fixture::new()?;
        let (worker, _) = f.worker(&server)?;
        let mut screen = Screen::new((160, 40), status());
        let mut output = Output::default();
        let stopped = AtomicBool::new(false);
        let count = Rc::new(Cell::new(0));
        let activated = Rc::new(Cell::new(false));
        struct Inputs {
            events: Vec<Event>,
            count: Rc<Cell<usize>>,
        }
        impl InputSource for Inputs {
            fn poll(&mut self, _: Duration) -> io::Result<Vec<Event>> {
                Ok(std::mem::take(&mut self.events))
            }
            fn termination_count(&mut self) -> io::Result<usize> {
                Ok(self.count.get())
            }
        }
        let mut events = send("/new");
        if signals == 0 {
            events.extend(send("/quit"));
        }
        let mut input = Inputs {
            events,
            count: Rc::clone(&count),
        };
        let mut directory = PathBuf::new();
        let mut temporary = PathBuf::new();
        let result = run(
            &mut screen,
            worker,
            &mut input,
            &mut output,
            &stopped,
            |_| {},
            &mut |_, _, _, _, _, _| {
                let new = f.new_session(&server).map_err(|e| e.to_string())?;
                directory = new.session.directory().to_owned();
                temporary = new.session.temporary_dir().to_owned();
                if signals > 0 {
                    count.set(signals);
                    stopped.store(true, Ordering::Release);
                }
                let activated = Rc::clone(&activated);
                Ok(new.on_start(move || activated.set(true)))
            },
        )?;
        assert_eq!(result, if signals == 0 { 0 } else { 130 });
        assert!(!activated.get(), "signals={signals}");
        assert!(
            matches!(
                read_records(&directory)?.last(),
                Some(Record::SessionEnd { .. })
            ),
            "signals={signals}"
        );
        assert!(!temporary.exists());
        assert!(server.requests()?.is_empty());
        server.shutdown()?;
    }
    Ok(())
}

// 関門: Agent の切り替えだけでは Worker が /new に古いプロジェクトを渡す退行を捕まえない。
#[test]
fn new_after_project_creation_uses_the_project_from_the_event() -> TestResult {
    use benitoiteh::approval::{ApprovalPolicy, InteractiveApprover};
    use benitoiteh::config::{Approval, Sandbox};
    let f = Fixture::new()?;
    let destination = f.root.join("created");
    let mut server = MockProvider::start(vec![
        ResponseScript::sse(response(
            json!({"tool_calls":[{"index":0,"id":"create","type":"function","function":{"name":"create_project","arguments":json!({"path":destination}).to_string()}}]}),
            "tool_calls",
        )),
        ResponseScript::sse(response(json!({"content":"Creation finished"}), "stop")),
    ])?;
    let mut prepared = f.new_session_in_mode(&server, Mode::Restricted)?;
    let (approver, requests) = InteractiveApprover::channel();
    prepared.agent = prepared.agent.with_approvals(
        Box::new(approver),
        ApprovalPolicy {
            approval: Approval::OnRequest,
            sandbox: Sandbox::WorkspaceWrite,
            sandboxed: true,
        },
    );
    let worker = Worker::start(prepared.agent, prepared.session)?.with_approval_requests(requests);
    let mut screen = Screen::new((160, 30), status());
    let mut output = Output::default();
    let mut input = Driver::new(
        output.clone(),
        vec![
            ("", send("Create")),
            (
                "[y] create and switch to this project",
                vec![key(KeyCode::Char('y'), KeyModifiers::NONE)],
            ),
            ("Creation finished", send("/new")),
            ("New session started.", send("/quit")),
        ],
    );
    let mut called = false;
    run(
        &mut screen,
        worker,
        &mut input,
        &mut output,
        &AtomicBool::new(false),
        |_| {},
        &mut |_, _, _, current, _, _| {
            assert_eq!(current.project, destination);
            called = true;
            let next = std::mem::ManuallyDrop::new(Fixture {
                root: f.root.clone(),
                project: destination.clone(),
                paths: f.paths.clone(),
                image_input: false,
            });
            let mut prepared = next
                .new_session_in_mode(&server, Mode::Restricted)
                .map_err(|error| error.to_string())?;
            prepared.diagnostics.push("New session started.".into());
            Ok(prepared)
        },
    )?;
    assert!(called);
    assert!(
        safe_output(&output.0.borrow())?
            .contains(&format!("Project changed to {}.", destination.display()))
    );
    server.shutdown()?;
    Ok(())
}

// 関門: 長い依頼の事実で承認が永久に無効になる退行を、80x24 の画面から実際の
// 移動・入力の復元までで守る。時刻の閾値は測らず、確認の通常のキーを渡す。
#[test]
fn long_tree_requests_can_be_confirmed_at_80_by_24_and_restore_the_full_input() -> TestResult {
    use std::sync::{Arc, mpsc};
    struct UntilMoved<'a> {
        driver: Driver,
        stopped: &'a AtomicBool,
    }
    impl InputSource for UntilMoved<'_> {
        fn poll(&mut self, wait: Duration) -> io::Result<Vec<Event>> {
            self.driver.poll(wait)
        }
        fn poll_timed(&mut self, wait: Duration) -> io::Result<Vec<(Event, Instant)>> {
            let events = self.driver.poll_timed(wait)?;
            if self.driver.steps.is_empty() {
                self.stopped.store(true, Ordering::Release);
            }
            Ok(events)
        }
        fn discard_pending(&mut self) -> io::Result<Vec<(Event, Instant)>> {
            Ok(Vec::new())
        }
    }
    for request in [
        (0..40)
            .map(|i| format!("line {i}: fix the parser"))
            .collect::<Vec<_>>()
            .join("\n"),
        "x".repeat(5000),
    ] {
        let mut server = MockProvider::start(vec![usage_response("original answer", 1, 1)])?;
        let f = rewind_fixture::Fixture::new()?;
        let mut agent = f.agent(&server)?;
        let (tx, _rx) = mpsc::sync_channel(1024);
        agent.run(request.clone(), Arc::new(AtomicBool::new(false)), tx)?;
        let worker = Worker::start(agent, f.session.clone())?;
        let mut screen = Screen::new((80, 24), status());
        let mut output = Output::default();
        let input = Driver::new(
            output.clone(),
            vec![
                ("", send("/tree")),
                (
                    "Select a branch or request",
                    vec![
                        key(KeyCode::Up, KeyModifiers::NONE),
                        key(KeyCode::Enter, KeyModifiers::NONE),
                    ],
                ),
                (
                    "Select branch move scope",
                    vec![key(KeyCode::Enter, KeyModifiers::NONE)],
                ),
                (
                    "[y] move",
                    vec![key(KeyCode::Char('y'), KeyModifiers::NONE)],
                ),
                ("Moved to the selected branch.", Vec::new()),
            ],
        );
        let stopped = AtomicBool::new(false);
        let mut input = UntilMoved {
            driver: input,
            stopped: &stopped,
        };
        run(
            &mut screen,
            worker,
            &mut input,
            &mut output,
            &stopped,
            |_| {},
            &mut |_, _, _, _, _, _| Err("unexpected new".into()),
        )?;
        assert!(input.driver.steps.is_empty());
        assert_eq!(
            screen.input(
                key(KeyCode::Enter, KeyModifiers::NONE),
                Duration::ZERO,
                false
            ),
            Action::Submit(request.clone())
        );
        let records = read_records(f.session.directory())?;
        assert_eq!(
            records
                .iter()
                .filter(|record| matches!(record, Record::Branch { .. }))
                .count(),
            1
        );
        let visible = safe_output(&output.0.borrow())?;
        assert!(!visible.contains("approval is disabled"));
        if request.contains('\n') {
            assert!(visible.contains("(40 lines)"));
        }
        server.shutdown()?;
    }
    Ok(())
}

// 関門: /fork before の選択、取り消し、依頼の入力欄への復元を、実際の働き手と画面で守る。
#[test]
fn fork_before_ignores_non_requests_and_restores_a_literal_slash_request() -> TestResult {
    let mut server = MockProvider::start(vec![
        rewind_fixture::response(&[]),
        rewind_fixture::response(&[]),
        rewind_fixture::response(&[]),
    ])?;
    let f = Fixture::new()?;
    let mut source = f.new_session(&server)?;
    for request in ["first", "/literal second"] {
        let (events, _received) = std::sync::mpsc::sync_channel(64);
        source.agent.run(
            request.into(),
            std::sync::Arc::new(AtomicBool::new(false)),
            events,
        )?;
    }
    let old_id = source.session.id().to_string();
    let old_dir = source.session.directory().to_owned();
    let worker = Worker::start(source.agent, source.session)?;
    let mut screen = Screen::new((160, 32), status());
    let mut output = Output::default();
    let mut input = Driver::new(
        output.clone(),
        vec![
            ("", send("/fork before")),
            (
                "Fork before request",
                vec![
                    key(KeyCode::Enter, KeyModifiers::NONE),
                    key(KeyCode::Up, KeyModifiers::NONE),
                    key(KeyCode::Up, KeyModifiers::NONE),
                    key(KeyCode::Up, KeyModifiers::NONE),
                    key(KeyCode::Enter, KeyModifiers::NONE),
                    key(KeyCode::Esc, KeyModifiers::NONE),
                ],
            ),
            ("Fork cancelled.", send("/fork before")),
            (
                "Fork before request",
                vec![
                    key(KeyCode::Up, KeyModifiers::NONE),
                    key(KeyCode::Enter, KeyModifiers::NONE),
                ],
            ),
            ("fork ready", {
                let mut events = vec![key(KeyCode::Char('c'), KeyModifiers::CONTROL)];
                events.extend(send("/rewind"));
                events
            }),
            ("No checkpoints", send("//literal second")),
            ("The run completed.", send("/quit")),
        ],
    );
    let mut copied_directory = PathBuf::new();
    let mut attempts = 0;
    run(
        &mut screen,
        worker,
        &mut input,
        &mut output,
        &AtomicBool::new(false),
        |_| {},
        &mut |_, _, _, current, source, target| {
            attempts += 1;
            let target = target.ok_or("fork target")?;
            let benitoiteh::session::ForkTarget::BeforeRequest(node) = target else {
                return Err("before request expected".into());
            };
            let records = read_records(source.directory()).map_err(|e| e.to_string())?;
            let request = records
                .iter()
                .find(|record| record.node() == Some(node))
                .and_then(benitoiteh::session::request_text)
                .ok_or("request")?;
            assert_eq!(request, "/literal second");
            let copied = source
                .fork(&f.paths, &current.project, target)
                .map_err(|e| e.to_string())?
                .session;
            copied_directory = copied.directory().to_owned();
            let mut new = f
                .session_in_mode(&server, current.mode, Some(copied))
                .map_err(|e| e.to_string())?
                .with_request(Some(request));
            new.diagnostics.push("fork ready".into());
            Ok(new)
        },
    )?;
    assert_eq!(attempts, 1);
    let visible = safe_output(&output.0.borrow())?;
    assert!(visible.contains("//literal second"));
    assert!(visible.contains("Request restored"));
    let copied = read_records(&copied_directory)?;
    assert!(
        matches!(copied.first(), Some(Record::Header(header)) if header.forked_from.as_ref().is_some_and(|source| source.session == old_id))
    );
    assert_eq!(
        copied
            .iter()
            .filter_map(benitoiteh::session::request_text)
            .collect::<Vec<_>>(),
        ["first", "/literal second"]
    );
    assert!(
        matches!(read_records(&old_dir)?.last(), Some(Record::SessionEnd { reason, .. }) if reason == "New session started.")
    );
    assert_eq!(server.requests()?.len(), 3);
    server.shutdown()?;
    Ok(())
}

// 作成時の関門: 利用者の定義するコマンドは、引数を埋めた文を依頼として送り、`/help` に説明とともに
// 並ぶ。説明の制御の文字は目に見える形で示す。`/init` は AGENTS.md がなければ決まった依頼を送り、
// あれば送らない（設計書 05-02「User-defined commands」「Commands starting with `/`」）。
#[test]
fn prompt_templates_and_init_send_requests_from_the_input_only() -> TestResult {
    let mut server = MockProvider::start(vec![
        ResponseScript::sse(response(json!({"content":"reviewed"}), "stop")),
        ResponseScript::sse(response(json!({"content":"initialized"}), "stop")),
    ])?;
    let f = Fixture::new()?;
    let prompts = f.root.join("prompts");
    fs::create_dir(&prompts)?;
    fs::write(
        prompts.join("review.md"),
        "---\ndescription: Review \u{1b}[2J the change\n---\nReview $ARGUMENTS carefully.\n",
    )?;
    let exclude = ExcludeRules::new(
        &f.project,
        &f.paths,
        &f.root.join("spill"),
        &ReadConfig::default(),
        &ReadConfig::default(),
    )?;
    let templates =
        benitoiteh::context::prompts::collect(&prompts, &f.project, &f.paths.home, false, &exclude);
    assert!(templates.notices.is_empty(), "{:?}", templates.notices);
    let (worker, _directory) = f.worker(&server)?;
    let mut with_templates = status();
    with_templates.templates = std::sync::Arc::new(templates);
    let mut screen = Screen::new((160, 30), with_templates);
    let mut output = Output::default();
    let mut input = Driver::new(
        output.clone(),
        vec![
            ("", send("/help")),
            ("Prompt templates:", send("/review src/a.rs")),
            ("reviewed", send("/init")),
            ("initialized", send("/quit")),
        ],
    );
    assert_eq!(
        run(
            &mut screen,
            worker,
            &mut input,
            &mut output,
            &AtomicBool::new(false),
            |_| {},
            &mut |_, _, _, _, _, _| Err("should not prepare".into())
        )?,
        0
    );
    let visible = safe_output(&output.0.borrow())?;
    assert!(visible.contains("/review"), "{visible}");
    assert!(visible.contains("Review \\x1b[2J the change"), "{visible}");
    let requests = server.requests()?;
    let last_user = |index: usize| {
        requests
            .get(index)
            .and_then(|request| request.body.pointer("/messages"))
            .and_then(serde_json::Value::as_array)
            .and_then(|messages| messages.last())
            .map(serde_json::Value::to_string)
            .unwrap_or_default()
    };
    assert!(
        last_user(0).contains("Review src/a.rs carefully."),
        "{}",
        last_user(0)
    );
    assert!(
        last_user(1).contains("Create an AGENTS.md file"),
        "{}",
        last_user(1)
    );
    assert_eq!(requests.len(), 2);
    server.shutdown()?;

    // AGENTS.md があるときは送らない。
    fs::write(f.project.join("AGENTS.md"), "rules\n")?;
    let mut server = MockProvider::start(vec![])?;
    let (worker, _directory) = f.worker(&server)?;
    let mut screen = Screen::new((160, 30), status());
    let mut output = Output::default();
    let mut input = Driver::new(
        output.clone(),
        vec![("", send("/init")), ("already exists", send("/quit"))],
    );
    assert_eq!(
        run(
            &mut screen,
            worker,
            &mut input,
            &mut output,
            &AtomicBool::new(false),
            |_| {},
            &mut |_, _, _, _, _, _| Err("should not prepare".into())
        )?,
        0
    );
    assert!(server.requests()?.is_empty());
    server.shutdown()?;
    Ok(())
}

// 作成時の関門: 一連の処理を終えたときの知らせは、前面を離れた端末でだけ、設定のコマンドを
// 決まった文を最後の引数にして起動する。前面にあるときは起動しない（設計書 05-02「Notifications」）。
#[test]
fn finished_runs_start_the_notification_command_only_when_unfocused() -> TestResult {
    use benitoiteh::config::NotificationsConfig;
    use benitoiteh::ui::tui::Notifier;
    let f = Fixture::new()?;
    let log = f.root.join("notified.log");
    let notifier = Notifier::new(&NotificationsConfig {
        terminal: false,
        command: vec![
            "/bin/sh".into(),
            "-c".into(),
            format!("printf '%s\\n' \"$1\" >> '{}'", log.display()),
            "sh".into(),
        ],
    });
    for focus in [Event::FocusGained, Event::FocusLost] {
        let mut server = MockProvider::start(vec![ResponseScript::sse(response(
            json!({"content":"LLM done"}),
            "stop",
        ))])?;
        let (worker, _directory) = f.worker(&server)?;
        let mut screen = Screen::new((160, 30), status()).with_notifier(notifier.clone());
        let mut output = Output::default();
        let mut first = vec![focus.clone()];
        first.extend(send("ordinary request"));
        let mut input = Driver::new(
            output.clone(),
            vec![("", first), ("LLM done", send("/quit"))],
        );
        assert_eq!(
            run(
                &mut screen,
                worker,
                &mut input,
                &mut output,
                &AtomicBool::new(false),
                |_| {},
                &mut |_, _, _, _, _, _| Err("should not prepare".into())
            )?,
            0
        );
        server.shutdown()?;
        if focus == Event::FocusGained {
            // 起動していないことは、次の起動の知らせが一行だけであることで確かめる。
            continue;
        }
        let started = Instant::now();
        while !fs::read_to_string(&log).is_ok_and(|text| text.ends_with('\n')) {
            assert!(started.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            fs::read_to_string(&log)?,
            "benitoiteh finished the request.\n"
        );
    }
    Ok(())
}

// 作成時の関門: `/export` は今の枝を、まだないファイルにだけ利用者だけが読める権限で書き、既にある
// ファイルは上書きしない。パスがなければプロジェクトの下に決まった名前で書く（設計書 01-05「Conversation export」）。
#[test]
fn export_command_writes_new_private_files_only() -> TestResult {
    use std::os::unix::fs::PermissionsExt;
    let mut server = MockProvider::start(vec![ResponseScript::sse(response(
        json!({"content":"LLM done"}),
        "stop",
    ))])?;
    let f = Fixture::new()?;
    fs::write(f.project.join("taken.md"), "keep me")?;
    let (worker, directory) = f.worker(&server)?;
    let id = directory
        .file_name()
        .ok_or("id")?
        .to_string_lossy()
        .into_owned();
    let mut screen = Screen::new((160, 30), status());
    let mut output = Output::default();
    let mut input = Driver::new(
        output.clone(),
        vec![
            ("", send("export me please")),
            ("LLM done", send("/export out.md")),
            ("Exported the conversation", send("/export taken.md")),
            ("Could not export the conversation", send("/export")),
            ("Exported the conversation", send("/quit")),
        ],
    );
    assert_eq!(
        run(
            &mut screen,
            worker,
            &mut input,
            &mut output,
            &AtomicBool::new(false),
            |_| {},
            &mut |_, _, _, _, _, _| Err("should not prepare".into())
        )?,
        0
    );
    server.shutdown()?;
    for path in [
        f.project.join("out.md"),
        f.project.join(format!("benitoiteh-{id}.md")),
    ] {
        let written = fs::read_to_string(&path)?;
        assert!(written.contains("## User\n\nexport me please"), "{written}");
        assert!(written.contains("## Assistant\n\nLLM done"), "{written}");
        assert_eq!(fs::metadata(&path)?.permissions().mode() & 0o777, 0o600);
    }
    assert_eq!(fs::read_to_string(f.project.join("taken.md"))?, "keep me");
    Ok(())
}

// 作成時の関門: Ctrl+G は入力欄を外部のエディタで書き、書いた文で入力欄を置き換える。下書きは
// 入力の履歴のディレクトリに置いて終えたら消し、エディタが失敗したら入力を保つ。エディタがなければ
// 知らせる（設計書 05-02「Input handling」）。
#[test]
fn external_editor_replaces_the_input_and_removes_the_draft() -> TestResult {
    let mut server = MockProvider::start(vec![ResponseScript::sse(response(
        json!({"content":"LLM done"}),
        "stop",
    ))])?;
    let f = Fixture::new()?;
    let ctrl_g = key(KeyCode::Char('g'), KeyModifiers::CONTROL);
    let editor = |script: &str| {
        Some(vec![
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            script.to_owned(),
            "sh".to_owned(),
        ])
    };
    // 失敗するエディタ、書き換えるエディタ、エディタなしの順に確かめる。
    for (command, expected) in [
        (editor("exit 3"), "The editor exited with an error"),
        (
            editor("printf 'edited %s\\n' \"$(cat \"$1\")\" > \"$1\""),
            "LLM done",
        ),
        (None, "Set VISUAL or EDITOR"),
    ] {
        let (worker, _directory) = f.worker(&server)?;
        let mut screen = Screen::new((160, 30), status()).with_editor(command.clone());
        screen.load_history(&f.paths, &f.project);
        let mut output = Output::default();
        let edits = command
            .as_ref()
            .is_some_and(|c| c.get(2).is_some_and(|s| s.starts_with("printf")));
        let mut first = vec![Event::Paste("draft".into()), ctrl_g.clone()];
        let mut last = Vec::new();
        if edits {
            first.push(key(KeyCode::Enter, KeyModifiers::NONE));
        } else {
            // 保った入力を Ctrl+C で空にしてから終える。
            last.push(key(KeyCode::Char('c'), KeyModifiers::CONTROL));
        }
        last.extend(send("/quit"));
        let mut input = Driver::new(output.clone(), vec![("", first), (expected, last)]);
        assert_eq!(
            run(
                &mut screen,
                worker,
                &mut input,
                &mut output,
                &AtomicBool::new(false),
                |_| {},
                &mut |_, _, _, _, _, _| Err("should not prepare".into())
            )?,
            0
        );
        let drafts = fs::read_dir(&f.paths.history_dir)?
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(".draft-"))
            .count();
        assert_eq!(drafts, 0);
    }
    let requests = server.requests()?;
    assert_eq!(requests.len(), 1);
    let sent = requests
        .first()
        .and_then(|request| request.body.pointer("/messages"))
        .map(serde_json::Value::to_string)
        .unwrap_or_default();
    assert!(sent.contains("edited draft"), "{sent}");
    assert!(!sent.contains("edited draft\\n"), "{sent}");
    server.shutdown()?;
    Ok(())
}

// 作成時の関門: `@` の後の Tab はプロジェクトのファイルのパスに替え、続けて押すと次の候補に替える。
// `.` で始まる名前、根の .gitignore が除くもの、リンクは候補にしない（設計書 05-02「Input handling」）。
#[test]
fn tab_completes_project_paths_after_at_signs() -> TestResult {
    let f = Fixture::new()?;
    fs::create_dir_all(f.project.join("src"))?;
    fs::create_dir_all(f.project.join(".hidden"))?;
    fs::write(f.project.join("src/main.rs"), "")?;
    fs::write(f.project.join("src/mapping.rs"), "")?;
    fs::write(f.project.join(".hidden/secret.rs"), "")?;
    fs::write(f.project.join(".gitignore"), "*.log\n")?;
    fs::write(f.project.join("build.log"), "")?;
    std::os::unix::fs::symlink("/etc/hostname", f.project.join("linked.txt"))?;
    let tab = || key(KeyCode::Tab, KeyModifiers::NONE);
    let enter = || key(KeyCode::Enter, KeyModifiers::NONE);
    for (typed, tabs, expected) in [
        ("look at @main", 1, "look at @src/main.rs"),
        ("look at @ma", 2, "look at @src/mapping.rs"),
        ("look at @ma", 3, "look at @src/main.rs"),
        ("@secret", 1, "@secret"),
        ("@build", 1, "@build"),
        ("@linked", 1, "@linked"),
        ("no mention", 1, "no mention"),
    ] {
        let mut screen = Screen::new((120, 24), status());
        screen.load_history(&f.paths, &f.project);
        screen.input(Event::Paste(typed.into()), Duration::ZERO, false);
        for _ in 0..tabs {
            assert_eq!(screen.input(tab(), Duration::ZERO, false), Action::None);
        }
        assert_eq!(
            screen.input(enter(), Duration::ZERO, false),
            Action::Submit(expected.into()),
            "{typed} with {tabs} tab(s)"
        );
    }
    // ほかのキーを挟むと、次の Tab は候補を選び直す。
    let mut screen = Screen::new((120, 24), status());
    screen.load_history(&f.paths, &f.project);
    screen.input(Event::Paste("@ma".into()), Duration::ZERO, false);
    screen.input(tab(), Duration::ZERO, false);
    screen.input(Event::Paste(" @map".into()), Duration::ZERO, false);
    screen.input(tab(), Duration::ZERO, false);
    assert_eq!(
        screen.input(enter(), Duration::ZERO, false),
        Action::Submit("@src/main.rs @src/mapping.rs".into())
    );
    Ok(())
}

// 作成時の関門: 処理の途中でないときに貼った画像のファイルの絶対パスは、文ではなく添付になり、
// 状態の行に名前が出て、次の依頼とともに read と同じ規則で読んで送る。中身は objects/ に置き、
// 記録には参照だけを書く。読まないファイルは添付せず、依頼も送らない（設計書 05-02「Input handling」）。
#[test]
fn pasted_image_paths_are_attached_with_the_read_rules() -> TestResult {
    let mut png = Vec::new();
    image::RgbImage::new(2, 2)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
    let mut server = MockProvider::start(vec![ResponseScript::sse(response(
        json!({"content":"LLM done"}),
        "stop",
    ))])?;
    let mut f = Fixture::new()?;
    f.image_input = true;
    let picture = f.project.join("shot one.png");
    fs::write(&picture, &png)?;
    let secret = f.project.join(".env.png");
    fs::write(&secret, &png)?;
    let (worker, directory) = f.worker(&server)?;
    let mut screen = Screen::new((160, 30), status());
    let mut output = Output::default();
    let quoted = format!("'{}'", picture.display());
    let mut input = Driver::new(
        output.clone(),
        vec![
            ("", vec![Event::Paste(quoted)]),
            ("images: shot one.png", send("describe this")),
            ("LLM done", vec![Event::Paste(secret.display().to_string())]),
            ("images: .env.png", send("and this")),
            ("Could not attach", send("/quit")),
        ],
    );
    assert_eq!(
        run(
            &mut screen,
            worker,
            &mut input,
            &mut output,
            &AtomicBool::new(false),
            |_| {},
            &mut |_, _, _, _, _, _| Err("should not prepare".into())
        )?,
        0
    );
    let requests = server.requests()?;
    assert_eq!(
        requests.len(),
        1,
        "the excluded attachment must not be sent"
    );
    let content = requests
        .first()
        .and_then(|request| request.body.pointer("/messages/1/content"))
        .and_then(serde_json::Value::as_array)
        .ok_or("content")?;
    let expected = format!("data:image/png;base64,{}", base64_encode(&png));
    assert!(
        content.iter().any(|part| part
            .pointer("/image_url/url")
            .and_then(serde_json::Value::as_str)
            == Some(expected.as_str())),
        "{content:?}"
    );
    assert!(
        !content
            .iter()
            .any(|part| part.to_string().contains("shot one.png"))
    );
    let records = read_records(&directory)?;
    let attached = records
        .iter()
        .find_map(|record| {
            if let Record::User { message, .. } = record
                && !message.images.is_empty()
            {
                Some(message.images.clone())
            } else {
                None
            }
        })
        .ok_or("recorded attachment")?;
    let hash = attached
        .first()
        .map(|image| image.sha256.clone())
        .ok_or("hash")?;
    assert_eq!(fs::read(directory.join("objects").join(&hash))?, png);
    assert!(!fs::read_to_string(directory.join("session.jsonl"))?.contains("base64"));
    server.shutdown()?;
    Ok(())
}

fn base64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::new();
    for chunk in data.chunks(3) {
        let byte = |index: usize| u32::from(chunk.get(index).copied().unwrap_or(0));
        let value = byte(0) << 16 | byte(1) << 8 | byte(2);
        for (index, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if index <= chunk.len() {
                let symbol = usize::try_from((value >> shift) & 63)
                    .ok()
                    .and_then(|position| ALPHABET.get(position))
                    .copied()
                    .unwrap_or(b'=');
                output.push(char::from(symbol));
            } else {
                output.push('=');
            }
        }
    }
    output
}

// 作成時の関門: `/model` は今の提供者とモデルと推論の度合いを示し、名前を添えると次の依頼から
// そのモデルへ送り、状態の行を替える（設計書 05-02「Commands starting with `/`」）。
#[test]
fn model_command_switches_the_model_for_the_next_request() -> TestResult {
    let mut server = MockProvider::start(vec![ResponseScript::sse(response(
        json!({"content":"LLM done"}),
        "stop",
    ))])?;
    let f = Fixture::new()?;
    let (worker, _directory) = f.worker(&server)?;
    let mut screen = Screen::new((160, 30), status());
    let mut output = Output::default();
    let mut input = Driver::new(
        output.clone(),
        vec![
            ("", send("/model")),
            (
                "model: mock-model; effort: high",
                send("/model other-model low"),
            ),
            ("prompt cache starts over", send("ordinary request")),
            ("LLM done", send("/quit")),
        ],
    );
    assert_eq!(
        run(
            &mut screen,
            worker,
            &mut input,
            &mut output,
            &AtomicBool::new(false),
            |_| {},
            &mut |_, _, _, _, _, _| Err("should not prepare".into())
        )?,
        0
    );
    let requests = server.requests()?;
    let body = &requests.first().ok_or("request")?.body;
    assert_eq!(body.get("model"), Some(&json!("other-model")));
    assert!(safe_output(&output.0.borrow())?.contains("mock/other-model"));
    server.shutdown()?;
    Ok(())
}
