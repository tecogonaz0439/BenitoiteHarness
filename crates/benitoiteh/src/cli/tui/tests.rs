//! 起動と画面の途中の信頼の確認を、端末の入力を差し替えて答えから決定まで通す
//! （設計書 03-01「Project trust」、07-01「Test principles」）。

use std::collections::BTreeSet;
use std::error::Error;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant, SystemTime};

use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

use super::*;
use crate::agent::{AgentStatus, ProjectTrust};
use crate::config::trust::TrustStore;
use crate::config::{Approval, Mode, Sandbox, paths::DataPaths};
use crate::session::SessionId;
use crate::ui::tui::InputSource;

type TestResult = Result<(), Box<dyn Error>>;

/// 信頼の画面に出す答えを一回だけ返す入力。最初の待ちは画面の提示に使い、
/// 次の待ちで答えのキーを返す。
struct TrustInput {
    stage: u8,
    key: Event,
}

impl TrustInput {
    fn new(code: KeyCode) -> Self {
        Self {
            stage: 0,
            key: Event::Key(KeyEvent::new(code, KeyModifiers::NONE)),
        }
    }
}

impl InputSource for TrustInput {
    fn poll(&mut self, _wait: Duration) -> io::Result<Vec<Event>> {
        Ok(Vec::new())
    }

    fn poll_timed(&mut self, _wait: Duration) -> io::Result<Vec<(Event, Instant)>> {
        self.stage = self.stage.saturating_add(1);
        if self.stage < 2 {
            return Ok(Vec::new());
        }
        let at = Instant::now()
            .checked_add(Duration::from_secs(1))
            .unwrap_or_else(Instant::now);
        Ok(vec![(self.key.clone(), at)])
    }
}

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            eprintln!("fs::remove_dir_all at {}: {error}", self.0.display());
        }
    }
}

struct Fixture {
    _temp: Temp,
    root: PathBuf,
    project: PathBuf,
    paths: DataPaths,
    args: ExecArgs,
}

impl Fixture {
    fn new() -> Result<Self, Box<dyn Error>> {
        let id = SessionId::generate(SystemTime::now())?;
        let root = std::env::temp_dir().join(format!("benitoiteh-tui-trust-{id}"));
        fs::create_dir(&root)?;
        let root = fs::canonicalize(root)?;
        let project = root.join("project");
        fs::create_dir_all(&project)?;
        for name in ["home", "tmp", "config"] {
            fs::create_dir_all(root.join(name))?;
        }
        let paths = DataPaths::from_values(
            Some(&root.join("home")),
            Some(&root.join("config")),
            Some(&root.join("state")),
            Some(&root.join("tmp")),
        )?;
        let args = ExecArgs::parse(["--mode", "normal", "request"])?;
        Ok(Self {
            _temp: Temp(root.clone()),
            root,
            project,
            paths,
            args,
        })
    }

    fn request(&self, plugins: bool) -> exec::TrustRequest {
        let mut locations = BTreeSet::new();
        locations.insert(PathBuf::from(".agents/skills"));
        if plugins {
            locations.insert(PathBuf::from(".agents/plugins"));
        }
        exec::TrustRequest {
            root: self.root.clone(),
            locations,
            added: Vec::new(),
            skills: true,
            plugins,
            prompts: false,
            model: false,
        }
    }
}

fn status(project: &Path, trust: Option<ProjectTrust>) -> AgentStatus {
    AgentStatus {
        session_id: "test".into(),
        mode: Mode::Normal,
        project: project.to_path_buf(),
        provider: "mock".into(),
        model: "model".into(),
        host: "host".into(),
        sandbox: Sandbox::WorkspaceWrite,
        sandbox_disabled: false,
        approval: Approval::OnRequest,
        benitoite_path: None,
        benitoite_version: None,
        safety: Default::default(),
        estimate: 0,
        context_window: None,
        instruction_files: Vec::new(),
        skipped_instructions: Vec::new(),
        plugins: Vec::new(),
        skipped_plugins: Vec::new(),
        plugin_notices: Vec::new(),
        skills: Vec::new(),
        skipped_skills: Vec::new(),
        project_trust: trust,
    }
}

fn screen() -> crate::ui::tui::Screen {
    crate::ui::tui::Screen::new(
        (200, 40),
        crate::ui::tui::Status {
            mode: Mode::Normal,
            provider: String::new(),
            model: String::new(),
            host: String::new(),
            sandbox: String::new(),
            sandbox_disabled: false,
            context_window: None,
            estimate: 0,
            templates: Default::default(),
        },
    )
}

// 関門: 起動の信頼の確認で押したキーが、画面から決定と保存まで届くことを確かめる。
// `ask_trust` の戻り値をもう一度取り出す退行（いつも信頼しないになる）を捕まえる。
#[test]
fn startup_trust_answers_from_the_screen_reach_the_decision_and_store() -> TestResult {
    for (code, trusted, saved) in [
        (KeyCode::Char('y'), true, Some(true)),
        (KeyCode::Char('s'), true, None),
        (KeyCode::Char('n'), false, None),
        (KeyCode::Esc, false, None),
        (KeyCode::Char('d'), false, Some(false)),
    ] {
        let f = Fixture::new()?;
        let request = f.request(false);
        let mut screen = screen();
        let mut input = TrustInput::new(code);
        let mut output = Vec::new();
        let terminated = AtomicBool::new(false);
        let mut answer = |request: &exec::TrustRequest| {
            trust_prompt(
                &mut screen,
                &mut input,
                &mut output,
                &terminated,
                |_| {},
                request,
            )
            .ok()
            .flatten()
        };
        let mut diagnostics = Vec::new();
        let decision = exec::decide_trust(
            &f.args,
            None,
            &f.paths,
            &request,
            &mut answer,
            &mut diagnostics,
        )
        .map_err(|error| error.to_string())?;
        assert_eq!(decision.trusted, trusted, "{code:?}: {diagnostics:?}");
        assert_eq!(
            decision.locations,
            if trusted {
                [PathBuf::from(".agents/skills")].into_iter().collect()
            } else {
                BTreeSet::new()
            },
            "{code:?}"
        );
        let stored = TrustStore::open(&f.paths)?.get(&f.root)?;
        assert_eq!(
            stored.as_ref().map(|decision| decision.trusted),
            saved,
            "{code:?}"
        );
        if trusted {
            assert!(decision.locations.contains(Path::new(".agents/skills")));
        }
        assert!(
            String::from_utf8_lossy(&output).contains("Trust this project?"),
            "{code:?}"
        );
    }
    Ok(())
}

// 関門: 画面の途中で置き場所が増えたときも、画面の [y] の答えが前の決定と保存へ届く。
#[test]
fn mid_session_trust_answer_from_the_screen_updates_the_previous_decision() -> TestResult {
    let f = Fixture::new()?;
    let previous = ProjectTrust {
        root: f.root.clone(),
        trusted: true,
        locations: [PathBuf::from(".agents/skills")].into_iter().collect(),
    };
    let current = status(&f.project, Some(previous));
    let overrides = exec::SessionOverrides::from(&current);
    let request = f.request(true);
    let mut screen = screen();
    let mut input = TrustInput::new(KeyCode::Char('y'));
    let mut output = Vec::new();
    let terminated = AtomicBool::new(false);
    let mut answer = |request: &exec::TrustRequest| {
        trust_prompt(
            &mut screen,
            &mut input,
            &mut output,
            &terminated,
            |_| {},
            request,
        )
        .ok()
        .flatten()
    };
    let mut diagnostics = Vec::new();
    let decision = exec::decide_trust(
        &f.args,
        Some(&overrides),
        &f.paths,
        &request,
        &mut answer,
        &mut diagnostics,
    )
    .map_err(|error| error.to_string())?;
    assert!(decision.trusted, "{diagnostics:?}");
    assert_eq!(
        decision.locations,
        [
            PathBuf::from(".agents/skills"),
            PathBuf::from(".agents/plugins")
        ]
        .into_iter()
        .collect()
    );
    let stored = TrustStore::open(&f.paths)?
        .get(&f.root)?
        .ok_or("the answer was not saved")?;
    assert!(stored.trusted);
    assert!(stored.locations.contains(".agents/plugins"));
    let shown = String::from_utf8_lossy(&output);
    assert!(shown.contains("New since trusted"), "{shown}");
    assert!(shown.contains(".agents/plugins"), "{shown}");
    Ok(())
}
