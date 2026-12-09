//! 既存のセッションを開くときの鎖錠の待ち方を、本物の記録と鎖錠で確かめる（設計書 01-05）。

use super::*;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> io::Result<Self> {
        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce).map_err(io::Error::other)?;
        let path = std::env::temp_dir().join(format!(
            "bh-session-lock-{:032x}",
            u128::from_ne_bytes(nonce)
        ));
        fs::create_dir(&path)?;
        Ok(Self(fs::canonicalize(path)?))
    }

    fn paths(&self) -> Result<DataPaths, Box<dyn std::error::Error>> {
        for name in ["home", "project", "state", "tmp"] {
            fs::create_dir(self.0.join(name))?;
        }
        Ok(DataPaths::from_values(
            Some(&self.0.join("home")),
            Some(&self.0.join("config")),
            Some(&self.0.join("state")),
            Some(&self.0.join("tmp")),
        )?)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _removed = fs::remove_dir_all(&self.0);
    }
}

fn create_with_header(
    paths: &DataPaths,
    id: &SessionId,
    project: &std::path::Path,
) -> Result<Session, Box<dyn std::error::Error>> {
    let session = Session::create(paths, id.clone())?;
    let mut writer = session.writer()?;
    writer.append(&Record::Header(Header {
        format: FORMAT_VERSION,
        session_id: id.to_string(),
        started_at: id.started_at_utc(),
        benitoiteh_version: "0.0.1".into(),
        mode: RecordedMode::Normal,
        project_dir: project.to_path_buf(),
        provider: RecordedProvider {
            name: "test".into(),
            base_url: "http://127.0.0.1:1".into(),
            model: "model".into(),
            adapter: crate::provider::AdapterKind::OpenAiChat,
        },
        benitoite: None,
        system_prompt_sha256: "0".repeat(64),
        tools_sha256: "0".repeat(64),
        after_write_check: None,
        completion_check: None,
        compaction: None,
        read_line_numbers: None,
        multiple_edits: None,
        nested_instructions: None,
        plan_tool: None,
        skills: Vec::new(),
        plugins: Vec::new(),
        forked_from: None,
    }))?;
    Ok(session)
}

// 関門: 別の記述が持つ鎖錠を待ち続けず、約 1 秒で今と同じ誤りを返す。
#[test]
fn opening_a_locked_session_waits_about_a_second_and_reports_locked() -> TestResult {
    let fixture = Fixture::new()?;
    let paths = fixture.paths()?;
    let id = SessionId::generate(SystemTime::now())?;
    let session = create_with_header(&paths, &id, &fixture.0.join("project"))?;
    let start = std::time::Instant::now();
    let Err(error) = Session::open(&paths, &id) else {
        return Err("the lock was not reported".into());
    };
    let elapsed = start.elapsed();
    assert!(matches!(error, SessionError::Locked), "{error:?}");
    assert!(elapsed >= Duration::from_millis(900), "{elapsed:?}");
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
    drop(session);
    Ok(())
}

// 関門: 子の fork から exec までの間だけ鎖錠が残る競合で、待って開き直せる。
#[test]
fn opening_succeeds_when_the_lock_is_released_while_waiting() -> TestResult {
    let fixture = Fixture::new()?;
    let paths = fixture.paths()?;
    let id = SessionId::generate(SystemTime::now())?;
    let session = create_with_header(&paths, &id, &fixture.0.join("project"))?;
    let start = std::time::Instant::now();
    let holder = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        drop(session);
    });
    let opened = Session::open(&paths, &id)?;
    let elapsed = start.elapsed();
    holder.join().map_err(|_| "the lock holder panicked")?;
    assert!(elapsed >= Duration::from_millis(150), "{elapsed:?}");
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
    drop(opened);
    Ok(())
}

// 関門: `--continue` の走査は、錠を取れない候補を待たずに飛ばし、錠の取れる候補を選ぶ。
#[test]
fn continue_scan_skips_a_locked_session_without_waiting() -> TestResult {
    let fixture = Fixture::new()?;
    let paths = fixture.paths()?;
    let project = fixture.0.join("project");
    let old_id = SessionId::generate(SystemTime::now() - Duration::from_secs(10))?;
    let old = create_with_header(&paths, &old_id, &project)?;
    drop(old);
    let new_id = SessionId::generate(SystemTime::now())?;
    let new = create_with_header(&paths, &new_id, &project)?;
    let start = std::time::Instant::now();
    let opened = continue_session(&paths, &project)?;
    let elapsed = start.elapsed();
    assert_eq!(opened.id(), &old_id);
    // 待つ開き方なら約 1 秒かかる。錠の取れる古い候補があれば、走査は待たない。
    assert!(elapsed < Duration::from_millis(500), "{elapsed:?}");
    drop(opened);
    drop(new);
    Ok(())
}

// 関門: 錠を取れる候補が無いときだけ、走査は約 1 秒待ってから今の誤りを返す。
#[test]
fn continue_scan_waits_for_a_single_locked_candidate() -> TestResult {
    let fixture = Fixture::new()?;
    let paths = fixture.paths()?;
    let project = fixture.0.join("project");
    let id = SessionId::generate(SystemTime::now())?;
    let session = create_with_header(&paths, &id, &project)?;
    let start = std::time::Instant::now();
    let result = continue_session(&paths, &project);
    let elapsed = start.elapsed();
    assert!(
        matches!(result, Err(SessionError::Invalid(_))),
        "{result:?}"
    );
    assert!(elapsed >= Duration::from_millis(800), "{elapsed:?}");
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
    drop(session);
    Ok(())
}

// 関門: 錠を持つ候補が走査の途中で手放されたら、待つ開き方で開く。
#[test]
fn continue_scan_opens_a_lock_released_while_waiting() -> TestResult {
    let fixture = Fixture::new()?;
    let paths = fixture.paths()?;
    let project = fixture.0.join("project");
    let id = SessionId::generate(SystemTime::now())?;
    let session = create_with_header(&paths, &id, &project)?;
    let start = std::time::Instant::now();
    let holder = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        drop(session);
    });
    let opened = continue_session(&paths, &project)?;
    let elapsed = start.elapsed();
    holder.join().map_err(|_| "the lock holder panicked")?;
    assert_eq!(opened.id(), &id);
    assert!(elapsed >= Duration::from_millis(150), "{elapsed:?}");
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
    drop(opened);
    Ok(())
}
