//! `benitoite_package_update` が本物の処理系と OS のサンドボックスで
//! `package.bnt` だけを書くことを確かめる（設計書 03-02、07-01）。

#![cfg(target_os = "macos")]

#[path = "support/processor.rs"]
mod processor;

use benitoiteh::config::writable::WritableLocations;
use benitoiteh::config::{Mode, child_environment};
use benitoiteh::safe_fs::ScopeRoot;
use benitoiteh::session::SessionId;
use benitoiteh::tools::{ApprovalStatus, Invocation, ToolContext, ToolSet, exclude::ExcludeRules};
use benitoiteh::{benitoite::RunContext, config::paths::DataPaths};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};

type TestResult = Result<(), Box<dyn Error>>;

#[derive(Clone, Copy)]
enum PackageForm {
    Root,
    Language,
    Dependency,
    Empty,
}

struct Fixture {
    root: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _removed = fs::remove_dir_all(&self.root);
    }
}

impl Fixture {
    fn new() -> Result<Self, Box<dyn Error>> {
        let root = std::env::temp_dir().join(format!(
            "bh-package-sandbox-{}",
            SessionId::generate(SystemTime::now())?
        ));
        fs::create_dir(&root)?;
        Ok(Self {
            root: fs::canonicalize(root)?,
        })
    }

    fn paths(&self) -> Result<DataPaths, Box<dyn Error>> {
        for name in [
            "config",
            "state",
            "tmp",
            "scratch",
            "session",
            "placeholders",
        ] {
            fs::create_dir_all(self.root.join(name))?;
        }
        Ok(DataPaths::from_values(
            Some(&self.root),
            Some(&self.root.join("config")),
            Some(&self.root.join("state")),
            Some(&self.root.join("tmp")),
        )?)
    }

    fn write_project(
        &self,
        main_dependency: bool,
        package_form: PackageForm,
    ) -> Result<(), Box<dyn Error>> {
        let project = self.root.join("project");
        fs::create_dir_all(project.join("deps/words"))?;
        fs::write(
            project.join("deps/words/package.bnt"),
            "language \"0.0.15\"\n\npackage Words\nend package\n",
        )?;
        fs::write(
            project.join("deps/words/Value.bnt"),
            "import Benitoite.Unofficial.IO.File\n\npublic function read() -> Unit uses File.Read\n  ()\nend function\n",
        )?;
        let main = "import Text.Value\n\nfunction main() -> Unit uses File.Read\n  Value.read()\nend function\n";
        fs::write(project.join("main.bnt"), main)?;
        if main_dependency {
            fs::write(
                project.join("main.bnt"),
                format!(
                    "language \"0.0.15\"\ndependency Text\n  path \"deps/words\"\nend dependency\n\n{main}"
                ),
            )?;
            match package_form {
                PackageForm::Language => {
                    fs::write(project.join("package.bnt"), "language \"0.0.15\"\n")?;
                }
                PackageForm::Dependency => {
                    fs::write(
                        project.join("package.bnt"),
                        "dependency Text\n  path \"deps/words\"\nend dependency\n",
                    )?;
                }
                PackageForm::Empty => {
                    fs::write(project.join("package.bnt"), "")?;
                }
                PackageForm::Root => {
                    return Err("main_dependency requires a main package form".into());
                }
            }
        } else {
            fs::write(
                project.join("package.bnt"),
                "language \"0.0.15\"\n\ndependency Text\n  path \"deps/words\"\nend dependency\n",
            )?;
        }
        Ok(())
    }

    fn context(&self, processor: PathBuf) -> Result<ToolContext, Box<dyn Error>> {
        let paths = self.paths()?;
        let project = ScopeRoot::open(self.root.join("project"))?;
        let temporary = ScopeRoot::open(self.root.join("tmp"))?;
        let spill = ScopeRoot::open(self.root.join("session"))?;
        let exclude = ExcludeRules::new(
            project.real_path(),
            &paths,
            spill.real_path(),
            &Default::default(),
            &Default::default(),
        )?;
        let helper = std::fs::canonicalize(env!("CARGO_BIN_EXE_benitoiteh"))?;
        let locations = WritableLocations {
            project: project.real_path().to_path_buf(),
            temporary: temporary.real_path().to_path_buf(),
            additional: Vec::new(),
        };
        let env = child_environment(
            [(
                std::ffi::OsString::from("PATH"),
                std::ffi::OsString::from("/usr/bin:/bin"),
            )],
            &BTreeSet::new(),
            &Default::default(),
            &locations.temporary,
            None,
        );
        let run = RunContext {
            scratch_auto_effects: BTreeSet::new(),
            test_timeout: Duration::from_secs(60),
            processor,
            helper,
            bubblewrap: PathBuf::from("/usr/bin/false"),
            scratch: self.root.join("scratch"),
            placeholders: self.root.join("placeholders"),
            env,
            locations,
            denied_candidates: Vec::new(),
            allowed_programs: Vec::new(),
            network: std::sync::Arc::new(benitoiteh::sandbox::proxy::NetworkGate::restricted(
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
}

fn snapshot(root: &Path) -> Result<BTreeMap<PathBuf, [u8; 32]>, Box<dyn Error>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            continue;
        }
        let mut hasher = Sha256::new();
        hasher.update(fs::read(&path)?);
        files.insert(path, hasher.finalize().into());
    }
    Ok(files)
}

fn run_tool(
    tools: &ToolSet,
    context: &ToolContext,
    approval: ApprovalStatus,
) -> Result<benitoiteh::tools::ToolOutput, Box<dyn Error>> {
    let call = tools.validate("benitoite_package_update", json!({"alias":"Text"}))?;
    let cancelled = AtomicBool::new(false);
    let confirmed = BTreeMap::new();
    let domains = BTreeSet::new();
    Ok(tools.execute_validated(
        context,
        &call,
        approval,
        Invocation {
            call_id: "package",
            cancelled: &cancelled,
            confirmed_effects: &confirmed,
            call_approved_effects: None,
            session_domains: &domains,
        },
    ))
}

// 関門: 下見は package.bnt を元に戻し、ほかのファイルを変えず、許された後の書き込みだけをする。
#[test]
fn preview_and_write_change_only_package_bnt() -> TestResult {
    let fixture = Fixture::new()?;
    fixture.write_project(false, PackageForm::Root)?;
    let processor = processor::benitoite()?;
    let context = fixture.context(processor)?;
    let tools = ToolSet::new(Mode::Restricted);
    let project = fixture.root.join("project");
    let before = snapshot(&project)?;
    let package_before = fs::read(project.join("package.bnt"))?;
    let preview = run_tool(&tools, &context, ApprovalStatus::Unapproved)?;
    assert!(preview.approval.is_some(), "{}", preview.text);
    assert_eq!(fs::read(project.join("package.bnt"))?, package_before);
    assert_eq!(snapshot(&project)?, before);
    let written = run_tool(&tools, &context, ApprovalStatus::Approved)?;
    assert!(!written.is_error, "{}", written.text);
    let after = fs::read(project.join("package.bnt"))?;
    assert!(after.windows(7).any(|w| w == b"sha256:"));
    assert!(after.windows(8).any(|w| w == b"effects "));
    let after_snapshot = snapshot(&project)?;
    for (path, digest) in &before {
        if path.ends_with("package.bnt") {
            continue;
        }
        assert_eq!(after_snapshot.get(path), Some(digest), "{}", path.display());
    }
    Ok(())
}

// 関門: 依存を main.bnt に書いたプロジェクトは、main.bnt を書かずに移すよう返す。
#[test]
fn dependencies_in_main_bnt_are_refused() -> TestResult {
    for package_form in [
        PackageForm::Language,
        PackageForm::Dependency,
        PackageForm::Empty,
    ] {
        let fixture = Fixture::new()?;
        fixture.write_project(true, package_form)?;
        let processor = processor::benitoite()?;
        let context = fixture.context(processor)?;
        let tools = ToolSet::new(Mode::Restricted);
        let main = fs::read(fixture.root.join("project/main.bnt"))?;
        let package = fs::read(fixture.root.join("project/package.bnt"))?;
        let preview = run_tool(&tools, &context, ApprovalStatus::Unapproved)?;
        assert!(preview.is_error, "{}", preview.text);
        assert!(
            preview
                .text
                .contains("move `language` and `dependency` into package.bnt"),
            "{}",
            preview.text
        );
        assert!(preview.approval.is_none());
        assert_eq!(fs::read(fixture.root.join("project/main.bnt"))?, main);
        assert_eq!(fs::read(fixture.root.join("project/package.bnt"))?, package);
        for entry in fs::read_dir(fixture.root.join("project"))? {
            let name = entry?.file_name();
            assert!(
                !name.to_string_lossy().starts_with(".main.bnt.package-"),
                "{}",
                name.to_string_lossy()
            );
        }
    }
    Ok(())
}

// 関門: 下見の後、確認を受ける前の package.bnt は元のままである。
#[test]
fn preview_leaves_package_bnt_unchanged() -> TestResult {
    let fixture = Fixture::new()?;
    fixture.write_project(false, PackageForm::Root)?;
    let processor = processor::benitoite()?;
    let context = fixture.context(processor)?;
    let tools = ToolSet::new(Mode::Restricted);
    let package = fs::read(fixture.root.join("project/package.bnt"))?;
    let preview = run_tool(&tools, &context, ApprovalStatus::Unapproved)?;
    assert!(preview.approval.is_some(), "{}", preview.text);
    assert_eq!(fs::read(fixture.root.join("project/package.bnt"))?, package);
    Ok(())
}

// 関門: 時間切れで止めても、処理系の一時ファイルを根に残さない。
#[test]
fn timeout_leaves_no_processor_temporary_file() -> TestResult {
    let fixture = Fixture::new()?;
    fixture.write_project(false, PackageForm::Root)?;
    // bash は最初の引数の `package` を、作業ディレクトリのスクリプトとして読む。
    // スクリプトは組み込みのコマンドだけを使い、外のプログラムを起動しない。
    let script = fixture.root.join("project/package");
    let marker = fixture.root.join("tmp/marker");
    let temporary_marker = fixture.root.join("tmp/temporary-marker");
    fs::write(
        &script,
        format!(
            "#!/bin/bash\ntrap 'exit 0' INT\nprintf 'ran' > '{}'\nname=\".package.bnt.package-$$\"\nif printf 'partial' > \"$name\"; then printf 'temporary' > '{}'; fi\nwhile :; do :; done\n",
            marker.display(),
            temporary_marker.display()
        ),
    )?;
    let context = fixture.context(PathBuf::from("/bin/bash"))?;
    let tools = ToolSet::new(Mode::Restricted);
    let package = fs::read(fixture.root.join("project/package.bnt"))?;
    let preview = run_tool(&tools, &context, ApprovalStatus::Unapproved)?;
    assert!(preview.is_error, "{}", preview.text);
    assert_eq!(preview.processor_launches, 1);
    assert!(preview.approval.is_none());
    assert_eq!(fs::read(fixture.root.join("project/package.bnt"))?, package);
    assert!(marker.exists(), "the slow processor did not start");
    assert!(
        temporary_marker.exists(),
        "the slow processor did not create its temporary file"
    );
    assert!(script.is_file());
    let mut names = fs::read_dir(fixture.root.join("project"))?
        .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
        .collect::<Result<Vec<_>, _>>()?;
    names.sort();
    assert_eq!(names, ["deps", "main.bnt", "package", "package.bnt"]);
    Ok(())
}
