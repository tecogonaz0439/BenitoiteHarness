//! マウントの優先順と起動前の拒否を、ホストの機能に依存せず検証する（実装プラン P0-07）。

use std::error::Error;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};

use super::*;
use crate::sandbox::PolicyConfig;

type TestResult = Result<(), Box<dyn Error>>;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Result<Self, Box<dyn Error>> {
        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce)?;
        let root = fs::canonicalize(std::env::temp_dir())?
            .join(format!("bh-mounts-{:032x}", u128::from_ne_bytes(nonce)));
        fs::create_dir(&root)?;
        fs::create_dir(root.join("write"))?;
        Ok(Self(root))
    }

    fn config(&self) -> PolicyConfig {
        PolicyConfig::new(vec![self.0.join("write")])
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            eprintln!("Could not remove {}: {error}", self.0.display());
        }
    }
}

// 作成時の関門: 後のマウントによる保護の上書き、親子順の逆転、過深の探索、祖先の留めの漏れを捕まえる。
// 引数列の契約だけを比較する。OS の拒否そのものは sandbox_linux が確かめる。
#[test]
fn mount_order_keeps_masks_after_writable_roots() -> TestResult {
    let f = Fixture::new()?;
    let w = f.0.join("write");
    let sub = w.join("sub");
    for path in [
        w.join(".GIT"),
        w.join("a/.git"),
        w.join("a/b/.BENITOITEH"),
        w.join("a/b/c/.git"),
        sub.clone(),
    ] {
        fs::create_dir_all(path)?;
    }
    let secret = f.0.join("secret");
    fs::create_dir(&secret)?;
    fs::write(secret.join("key"), b"secret")?;
    let denied_file = w.join("secret-file");
    fs::write(&denied_file, b"secret")?;
    for allow_ip in [false, true] {
        let mut config = f.config();
        config.writable = vec![sub.clone(), w.clone()];
        config.denied_read = vec![
            secret.join("key"),
            denied_file.clone(),
            secret.clone(),
            secret.clone(),
        ];
        config.allow_ip = allow_ip;
        let mut plan = build(
            &SandboxPolicy::new(config)?,
            &f.0,
            &f.0,
            &f.0.join("placeholders"),
            None,
        )?;
        let cover = plan.cleanup.cover.as_ref().ok_or("Missing cover")?;
        let mut expected: Vec<OsString> = [
            "--unshare-user",
            "--unshare-pid",
            "--as-pid-1",
            "--unshare-ipc",
            "--disable-userns",
            "--new-session",
            "--die-with-parent",
            "--cap-drop",
            "ALL",
        ]
        .map(OsString::from)
        .to_vec();
        if !allow_ip {
            expected.push("--unshare-net".into());
        }
        expected.extend(
            ["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc"].map(OsString::from),
        );
        for path in [&w, &sub] {
            expected.extend([
                OsString::from("--bind"),
                path.as_os_str().to_owned(),
                path.as_os_str().to_owned(),
            ]);
        }
        // 入れ子の守る場所の祖先は、守る場所より先に、書ける形で留める。
        for path in [w.join("a"), w.join("a/b")] {
            expected.extend([
                OsString::from("--bind"),
                path.as_os_str().to_owned(),
                path.as_os_str().to_owned(),
            ]);
        }
        for path in [w.join(".GIT"), w.join("a/.git"), w.join("a/b/.BENITOITEH")] {
            expected.extend([
                OsString::from("--ro-bind"),
                path.as_os_str().to_owned(),
                path.as_os_str().to_owned(),
            ]);
        }
        let missing = [
            w.join(".git"),
            w.join(".benitoiteh"),
            w.join(".agents"),
            sub.join(".git"),
            sub.join(".benitoiteh"),
            sub.join(".agents"),
        ];
        for path in &missing {
            expected.extend([
                OsString::from("--perms"),
                OsString::from("555"),
                OsString::from("--tmpfs"),
                path.as_os_str().to_owned(),
                OsString::from("--remount-ro"),
                path.as_os_str().to_owned(),
            ]);
        }
        expected.extend([
            OsString::from("--perms"),
            OsString::from("000"),
            OsString::from("--tmpfs"),
            secret.as_os_str().to_owned(),
            OsString::from("--remount-ro"),
            secret.as_os_str().to_owned(),
        ]);
        expected.extend([
            OsString::from("--ro-bind"),
            cover.as_os_str().to_owned(),
            denied_file.as_os_str().to_owned(),
            OsString::from("--chdir"),
            f.0.as_os_str().to_owned(),
        ]);
        assert_eq!(plan.args, expected);
        assert_eq!(plan.cleanup.directories, missing);
        assert!(!cover.starts_with(&w));
        let metadata = fs::symlink_metadata(cover)?;
        assert!(metadata.is_file());
        assert_eq!(metadata.len(), 0);
        assert_eq!(metadata.permissions().mode() & 0o7777, 0);
        let cover = cover.clone();
        plan.cleanup.finish()?;
        assert!(!cover.exists());
    }
    Ok(())
}

// 作成時の関門: gitdir の相対パス、追加の守る名前、消えた秘密の扱いを固定する。
#[test]
fn gitdir_and_custom_protection_use_the_same_mount_precedence() -> TestResult {
    let f = Fixture::new()?;
    let w = f.0.join("write");
    let gitdir = w.join("metadata");
    fs::create_dir(&gitdir)?;
    fs::create_dir(w.join(".benitoiteh"))?;
    fs::write(w.join(".git"), b"gitdir: metadata\n")?;
    let removed = f.0.join("removed");
    fs::write(&removed, b"secret")?;
    let mut config = f.config();
    config.protected_names.push(".extra".into());
    config.denied_read.push(removed.clone());
    let policy = SandboxPolicy::new(config)?;
    fs::remove_file(removed)?;
    let mut plan = build(&policy, &f.0, &f.0, &f.0.join("placeholders"), None)?;
    let mut expected: Vec<OsString> = [
        "--unshare-user",
        "--unshare-pid",
        "--as-pid-1",
        "--unshare-ipc",
        "--disable-userns",
        "--new-session",
        "--die-with-parent",
        "--cap-drop",
        "ALL",
        "--unshare-net",
        "--ro-bind",
        "/",
        "/",
        "--dev",
        "/dev",
        "--proc",
        "/proc",
    ]
    .map(OsString::from)
    .to_vec();
    expected.extend([
        OsString::from("--bind"),
        w.as_os_str().to_owned(),
        w.as_os_str().to_owned(),
    ]);
    for path in [w.join(".benitoiteh"), w.join(".git")] {
        expected.extend([
            OsString::from("--ro-bind"),
            path.as_os_str().to_owned(),
            path.as_os_str().to_owned(),
        ]);
    }
    let agents = w.join(".agents");
    let extra = w.join(".extra");
    expected.extend([
        OsString::from("--perms"),
        OsString::from("555"),
        OsString::from("--tmpfs"),
        agents.as_os_str().to_owned(),
        OsString::from("--remount-ro"),
        agents.as_os_str().to_owned(),
        OsString::from("--perms"),
        OsString::from("555"),
        OsString::from("--tmpfs"),
        extra.as_os_str().to_owned(),
        OsString::from("--remount-ro"),
        extra.as_os_str().to_owned(),
        OsString::from("--ro-bind"),
        gitdir.as_os_str().to_owned(),
        gitdir.as_os_str().to_owned(),
        OsString::from("--chdir"),
        f.0.as_os_str().to_owned(),
    ]);
    assert_eq!(plan.args, expected);
    assert_eq!(plan.cleanup.directories, [agents, extra]);
    assert!(plan.cleanup.cover.is_none());
    plan.cleanup.finish()?;
    Ok(())
}

// 作成時の関門: 方針を作った後のリンクの出現と、不正な gitdir を起動前に拒否する。
#[test]
fn mutable_links_and_invalid_gitdir_fail_before_launch() -> TestResult {
    let f = Fixture::new()?;
    let w = f.0.join("write");
    let policy = SandboxPolicy::new(f.config())?;
    for path in [w.join(".git"), w.join("a/.git")] {
        fs::create_dir_all(path.parent().ok_or("Missing parent")?)?;
        symlink(&f.0, &path)?;
        assert!(matches!(
            build(&policy, &f.0, &f.0, &f.0.join("placeholders"), None),
            Err(SandboxError::InvalidPolicy(_))
        ));
        fs::remove_file(path)?;
    }
    symlink(&f.0, w.join("link"))?;
    for contents in [
        "wrong",
        "gitdir: missing",
        "gitdir: link",
        "gitdir:\n",
        "gitdir: metadata\nextra",
    ] {
        fs::write(w.join(".git"), contents)?;
        assert!(
            build(&policy, &f.0, &f.0, &f.0.join("placeholders"), None).is_err(),
            "{contents}"
        );
    }
    fs::remove_file(w.join(".git"))?;
    let denied = w.join("secret");
    fs::create_dir(&denied)?;
    let mut config = f.config();
    config.denied_read.push(denied.clone());
    let policy = SandboxPolicy::new(config)?;
    fs::remove_dir(&denied)?;
    symlink(&f.0, &denied)?;
    assert!(matches!(
        build(&policy, &f.0, &f.0, &f.0.join("placeholders"), None),
        Err(SandboxError::InvalidPolicy(_))
    ));
    Ok(())
}

// 作成時の関門: パスを UTF-8 に置き換えたり、ハッシュの名前が変わると別の錠になる。
// 記録のバイト列と既知の SHA-256 を確かめ、相対パスと不一致の記録が削除だけになる境界を守る。
#[test]
fn placeholder_records_preserve_path_bytes_and_validate_record_identity() -> TestResult {
    use std::os::unix::ffi::OsStringExt;
    let f = Fixture::new()?;
    let directory = f.0.join("placeholders");
    let store = Store::prepare(&directory, &[])?;
    let bytes = b"/placeholder-\xff/.benitoiteh";
    let mut placeholder = store.lock(PathBuf::from(OsString::from_vec(bytes.to_vec())))?;
    placeholder.record_missing()?;
    let record =
        directory.join("6b976ac00bf2e3b6ff5f6296fa087deb25c7ced255066765ede6c58ed3cac9f5.path");
    assert_eq!(fs::read(&record)?, bytes);
    // 固定の絶対パスを片付ける処理には渡さず、記録の生成だけを確かめる。
    fs::remove_file(record)?;
    drop(placeholder);
    for (name, bytes) in [
        (
            "d2d9e1f13413d3e07064d629ac3341a6e1d6a5eb0895e76a3c66df19307a56f0",
            b"relative".as_slice(),
        ),
        (
            "0e16e3abe8b3c19aad4caa4c6442c20df7de439fa94aa276b494a92e13545011",
            b"/different".as_slice(),
        ),
    ] {
        let record = directory.join(format!("{name}.path"));
        fs::write(&record, bytes)?;
        Store::prepare(&directory, &[])?;
        assert!(!record.exists());
    }
    let malformed = directory.join(OsString::from_vec(b"\xff.path".to_vec()));
    fs::write(&malformed, b"invalid hash")?;
    Store::prepare(&directory, &[])?;
    assert!(!malformed.exists());
    Ok(())
}

fn stage_shapes(f: &Fixture) -> Result<(PathBuf, PathBuf), Box<dyn Error>> {
    let project = f.0.join("project");
    for path in [
        project.join("sub"),
        project.join(".git"),
        project.join("deps"),
    ] {
        fs::create_dir_all(path)?;
    }
    fs::write(project.join("package.bnt"), b"language \"0.0.15\"\n")?;
    fs::write(project.join("main.bnt"), b"main\n")?;
    fs::create_dir(project.join("sub/secret-dir"))?;
    fs::write(project.join("sub/secret-dir/key"), b"secret\n")?;
    fs::write(project.join("secret-file"), b"secret\n")?;
    symlink("main.bnt", project.join("link"))?;
    let stage = f.0.join("stage");
    fs::DirBuilder::new().mode(0o700).create(&stage)?;
    fs::write(stage.join("package.bnt"), b"language \"0.0.15\"\n")?;
    fs::set_permissions(stage.join("package.bnt"), fs::Permissions::from_mode(0o644))?;
    fs::create_dir(f.0.join("scratch"))?;
    Ok((project, stage))
}

fn staged_config(project: &Path) -> Result<PolicyConfig, Box<dyn Error>> {
    let mut config = PolicyConfig::new(vec![project.parent().ok_or("parent")?.join("write")]);
    config.replaceable_file = Some(project.join("package.bnt"));
    config.denied_read = vec![
        fs::canonicalize(project.join("sub/secret-dir"))?,
        fs::canonicalize(project.join("secret-file"))?,
    ];
    Ok(config)
}

fn position(args: &[OsString], sequence: &[&OsStr]) -> Option<usize> {
    args.windows(sequence.len()).position(|window| {
        window
            .iter()
            .map(OsString::as_os_str)
            .eq(sequence.iter().copied())
    })
}

// 関門: 段の場所を根に重ね、根の直下の package.bnt を除く項目を読み取りだけで重ね、
// 読ませない場所の覆いをその後に置く。package.bnt は重ね直さない。方針は製品と同じく、
// replaceable_file を根の package.bnt にし、cwd をその根にする。
#[test]
fn staged_root_is_overlaid_before_denied_covers_and_skips_package_bnt() -> TestResult {
    let f = Fixture::new()?;
    let (project, stage) = stage_shapes(&f)?;
    let policy = SandboxPolicy::new(staged_config(&project)?)?;
    let mut plan = build(
        &policy,
        &project,
        &f.0.join("scratch"),
        &f.0.join("placeholders"),
        Some(&stage),
    )?;
    let bind = [OsStr::new("--bind"), stage.as_os_str(), project.as_os_str()];
    let bind_at = position(&plan.args, &bind).ok_or("missing stage bind")?;
    let writable_root = f.0.join("write");
    let writable = [
        OsStr::new("--bind"),
        writable_root.as_os_str(),
        writable_root.as_os_str(),
    ];
    let writable_at = position(&plan.args, &writable).ok_or("missing writable bind")?;
    assert!(writable_at < bind_at, "{:?}", plan.args);
    for name in ["main.bnt", "sub", ".git", "secret-file"] {
        let path = project.join(name);
        let item = [OsStr::new("--ro-bind"), path.as_os_str(), path.as_os_str()];
        let item_at = position(&plan.args, &item)
            .ok_or_else(|| format!("missing read-only overlay for {name}"))?;
        assert!(bind_at < item_at, "{name}: {:?}", plan.args);
    }
    let link_path = project.join("link");
    let link = [
        OsStr::new("--symlink"),
        OsStr::new("main.bnt"),
        link_path.as_os_str(),
    ];
    let link_at = position(&plan.args, &link).ok_or("missing symlink overlay")?;
    assert!(bind_at < link_at, "{:?}", plan.args);
    let package = project.join("package.bnt");
    assert!(
        !plan
            .args
            .iter()
            .any(|argument| argument.as_os_str() == package.as_os_str()),
        "package.bnt was overlaid: {:?}",
        plan.args
    );
    let secret = project.join("sub/secret-dir");
    let denied = [
        OsStr::new("--perms"),
        OsStr::new("000"),
        OsStr::new("--tmpfs"),
        secret.as_os_str(),
        OsStr::new("--remount-ro"),
        secret.as_os_str(),
    ];
    let denied_at = position(&plan.args, &denied).ok_or("missing denied cover")?;
    assert!(
        link_at < denied_at && bind_at < denied_at,
        "the covers must come after the item overlays: {:?}",
        plan.args
    );
    let cover = plan.cleanup.cover.as_ref().ok_or("missing cover file")?;
    let denied_file_path = project.join("secret-file");
    let denied_file = [
        OsStr::new("--ro-bind"),
        cover.as_os_str(),
        denied_file_path.as_os_str(),
    ];
    let denied_file_at = position(&plan.args, &denied_file).ok_or("missing file cover")?;
    assert!(denied_at < denied_file_at, "{:?}", plan.args);
    plan.cleanup.finish()?;
    Ok(())
}

// 関門: 段の場所 S の各誤りを、bubblewrap を起動する前に拒む。
#[test]
fn stage_validation_rejects_each_invalid_shape() -> TestResult {
    let f = Fixture::new()?;
    let (project, stage) = stage_shapes(&f)?;
    let good = staged_config(&project)?;
    assert!(
        build(
            &SandboxPolicy::new(good.clone())?,
            &project,
            &f.0.join("scratch"),
            &f.0.join("placeholders"),
            Some(&stage),
        )
        .is_ok(),
        "the correct stage was rejected"
    );
    // replaceable_file と S の片方だけがある。
    assert!(matches!(
        build(
            &SandboxPolicy::new(good.clone())?,
            &project,
            &f.0.join("scratch"),
            &f.0.join("placeholders"),
            None,
        ),
        Err(SandboxError::InvalidPolicy(text::STAGE_REQUIRED))
    ));
    let mut without_replaceable = good.clone();
    without_replaceable.replaceable_file = None;
    assert!(matches!(
        build(
            &SandboxPolicy::new(without_replaceable)?,
            &project,
            &f.0.join("scratch"),
            &f.0.join("placeholders"),
            Some(&stage),
        ),
        Err(SandboxError::InvalidPolicy(text::STAGE_UNEXPECTED))
    ));
    // 置き換えるファイルの親が、重ねる根（cwd）と違う。
    let other_root = f.0.join("other-root");
    fs::create_dir(&other_root)?;
    let other_package = other_root.join("package.bnt");
    fs::write(&other_package, b"x")?;
    let mut wrong_root = good.clone();
    wrong_root.replaceable_file = Some(fs::canonicalize(&other_package)?);
    assert!(matches!(
        build(
            &SandboxPolicy::new(wrong_root)?,
            &project,
            &f.0.join("scratch"),
            &f.0.join("placeholders"),
            Some(&stage),
        ),
        Err(SandboxError::InvalidPolicy(text::INVALID_REPLACEABLE_FILE))
    ));

    let cases: Vec<(&str, PathBuf)> = vec![
        ("mode", {
            let path = f.0.join("stage-mode");
            fs::DirBuilder::new().mode(0o755).create(&path)?;
            fs::write(path.join("package.bnt"), b"x")?;
            path
        }),
        ("under_writable", {
            let path = f.0.join("write/stage");
            fs::DirBuilder::new().mode(0o700).create(&path)?;
            fs::write(path.join("package.bnt"), b"x")?;
            path
        }),
        ("inside_project", {
            let path = project.join("stage");
            fs::DirBuilder::new().mode(0o700).create(&path)?;
            fs::write(path.join("package.bnt"), b"x")?;
            path
        }),
        ("extra_entry", {
            let path = f.0.join("stage-extra");
            fs::DirBuilder::new().mode(0o700).create(&path)?;
            fs::write(path.join("package.bnt"), b"x")?;
            fs::write(path.join("other"), b"x")?;
            path
        }),
        ("missing_package", {
            let path = f.0.join("stage-missing");
            fs::DirBuilder::new().mode(0o700).create(&path)?;
            path
        }),
        ("package_symlink", {
            let path = f.0.join("stage-link");
            fs::DirBuilder::new().mode(0o700).create(&path)?;
            symlink(project.join("package.bnt"), path.join("package.bnt"))?;
            path
        }),
        ("package_hard_link", {
            let source = f.0.join("hard-source");
            fs::write(&source, b"x")?;
            let path = f.0.join("stage-hard");
            fs::DirBuilder::new().mode(0o700).create(&path)?;
            fs::hard_link(&source, path.join("package.bnt"))?;
            path
        }),
        ("noncanonical", f.0.join("stage/.")),
    ];
    for (case, path) in cases {
        let mut config = good.clone();
        config.replaceable_file = Some(project.join("package.bnt"));
        let result = build(
            &SandboxPolicy::new(config)?,
            &project,
            &f.0.join("scratch"),
            &f.0.join("placeholders"),
            Some(&path),
        );
        assert!(
            matches!(result, Err(SandboxError::InvalidPolicy(_))),
            "{case} was accepted"
        );
    }
    Ok(())
}

// 関門: 引数の合計が上限を超えたら、項目を落とさずに失敗させる。
#[test]
fn argument_budget_rejects_instead_of_dropping_items() {
    let args = (0..100)
        .map(|index| OsString::from(format!("/root/entry-{index:04}")))
        .collect::<Vec<_>>();
    assert!(check_argument_budget_with_limit(&args, 1024, 1_000_000).is_ok());
    assert!(matches!(
        check_argument_budget_with_limit(&args, 1024, 4_000),
        Err(SandboxError::InvalidPolicy(text::TOO_MANY_ARGUMENTS))
    ));
    assert!(matches!(
        check_argument_budget_with_limit(&args, 128 * 1024, 1_000_000),
        Err(SandboxError::InvalidPolicy(text::POLICY_ARGUMENT_TOO_LARGE))
    ));
    let huge = [OsString::from("x".repeat(128 * 1024))];
    assert!(matches!(
        check_argument_budget_with_limit(&huge, 1, 1_000_000),
        Err(SandboxError::InvalidPolicy(text::TOO_MANY_ARGUMENTS))
    ));
}
