//! 方針の検証と、パスを文から分離する契約を確かめる（設計書 03-02、実装プラン P0-04「テスト」）。

use std::error::Error;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use super::{PolicyConfig, ProgramAccess, ReadAccess, SandboxError, SandboxPolicy};

type TestResult = Result<(), Box<dyn Error>>;

// 関門: 実測した四名の欠落と、sysctl 全体・接頭辞・未確認の名前や非通信時の IPC/Mach への拡大を捕まえる。
// OS での動作は sandbox_macos の正負の対照が確かめる。
#[test]
fn seatbelt_allows_only_the_measured_sysctls_and_scoped_network_exceptions() -> TestResult {
    let profile = SandboxPolicy::new(PolicyConfig::without_writable())?.seatbelt_profile();
    let mut rules: Vec<_> = profile
        .source
        .lines()
        .filter(|line| !line.trim_start().starts_with(';') && line.contains("sysctl-read"))
        .collect();
    rules.sort_unstable();
    assert_eq!(
        rules,
        [
            "(allow sysctl-read (sysctl-name \"hw.memsize\"))",
            "(allow sysctl-read (sysctl-name \"hw.ncpu\"))",
            "(allow sysctl-read (sysctl-name \"hw.pagesize\"))",
            "(allow sysctl-read (sysctl-name \"hw.pagesize_compat\"))",
        ],
        "{}",
        profile.source
    );
    assert!(
        !profile
            .source
            .lines()
            .any(|line| !line.trim_start().starts_with(';') && line.contains("mach-lookup")),
        "{}",
        profile.source
    );
    assert!(
        !profile
            .source
            .lines()
            .any(|line| !line.trim_start().starts_with(';') && line.contains("mDNSResponder")),
        "{}",
        profile.source
    );
    let mut online = PolicyConfig::without_writable();
    online.allow_ip = true;
    let online_profile = SandboxPolicy::new(online)?.seatbelt_profile();
    assert!(
        online_profile
            .source
            .contains("(allow network-outbound (literal \"/private/var/run/mDNSResponder\"))")
    );
    assert!(online_profile.source.contains(
        "(allow mach-lookup (global-name \"com.apple.trustd\") (global-name \"com.apple.trustd.agent\") (global-name \"com.apple.TrustEvaluationAgent\"))"
    ));
    let mut proxy_only = PolicyConfig::without_writable();
    proxy_only.allow_loopback_port = std::num::NonZeroU16::new(12345);
    #[cfg(not(target_os = "macos"))]
    assert!(SandboxPolicy::new(proxy_only).is_err());
    #[cfg(target_os = "macos")]
    {
        let proxy_profile = SandboxPolicy::new(proxy_only)?.seatbelt_profile();
        assert!(
            !proxy_profile.source.contains("mDNSResponder"),
            "{}",
            proxy_profile.source
        );
        assert!(proxy_profile.source.contains(
            "(allow mach-lookup (global-name \"com.apple.trustd\") (global-name \"com.apple.trustd.agent\") (global-name \"com.apple.TrustEvaluationAgent\"))"
        ));
    }
    Ok(())
}

// 関門: 古い JSON と製品の既定値を変えず、0 や桁あふれを通信の例外にしない。
#[test]
fn loopback_port_defaults_and_json_validation() -> TestResult {
    let config = PolicyConfig::without_writable();
    assert_eq!(config.allow_loopback_port, None);
    let mut json = serde_json::to_value(&config)?;
    json.as_object_mut()
        .ok_or("object")?
        .remove("allow_loopback_port");
    assert_eq!(
        serde_json::from_value::<PolicyConfig>(json.clone())?.allow_loopback_port,
        None
    );
    for invalid in [0, -1, 65536] {
        json.as_object_mut()
            .ok_or("object")?
            .insert("allow_loopback_port".into(), invalid.into());
        assert!(serde_json::from_value::<PolicyConfig>(json.clone()).is_err());
    }
    for port in [1, 65535] {
        json.as_object_mut()
            .ok_or("object")?
            .insert("allow_loopback_port".into(), port.into());
        let parsed = serde_json::from_value::<PolicyConfig>(json.clone())?;
        assert_eq!(
            parsed.allow_loopback_port.map(std::num::NonZeroU16::get),
            Some(port)
        );
        #[cfg(target_os = "linux")]
        assert!(SandboxPolicy::new(parsed).is_err());
        #[cfg(target_os = "macos")]
        {
            let profile = SandboxPolicy::new(parsed)?.seatbelt_profile();
            let rules: Vec<_> = profile
                .source
                .lines()
                .filter(|line| line.contains("network-"))
                .collect();
            assert_eq!(
                rules,
                vec![format!(
                    "(allow network-outbound (remote ip \"localhost:{port}\"))"
                )]
            );
        }
    }
    Ok(())
}

struct Fixture(PathBuf);

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

impl Fixture {
    fn new() -> Result<Self, Box<dyn Error>> {
        let parent = fs::canonicalize(std::env::temp_dir())?;
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let sequence = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(
            "bh-policy-{}-{nonce}-{sequence}",
            std::process::id()
        ));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            eprintln!("Could not remove {}: {error}", self.0.display());
        }
    }
}

// 作成時の関門: JSON からの生成で検査を迂回する退行を、方針の公開の入口で捕まえる。
#[test]
fn json_round_trip_preserves_rules_and_rejects_invalid_policy() -> TestResult {
    let fixture = Fixture::new()?;
    let writable = fixture.0.join("write");
    let secret = fixture.0.join("secret");
    fs::create_dir(&writable)?;
    fs::create_dir(&secret)?;
    let mut config = PolicyConfig::new(vec![writable]);
    config.denied_read.push(secret);
    config.readable = ReadAccess::Roots(vec![fixture.0.clone()]);
    config.programs = ProgramAccess::Only(vec![fs::canonicalize(std::env::current_exe()?)?]);
    config.allow_ip = true;
    config.protected_names.push(".Cache-2_data".into());
    assert!(config.deny_exec_in_writable);
    for deny_exec in [false, true] {
        config.deny_exec_in_writable = deny_exec;
        let policy = SandboxPolicy::new(config.clone())?;
        let json = serde_json::to_string(&policy)?;
        assert_eq!(serde_json::from_str::<SandboxPolicy>(&json)?, policy);
    }
    let mut omitted = serde_json::to_value(&config)?;
    assert!(
        omitted
            .as_object_mut()
            .ok_or("Policy must be an object")?
            .remove("deny_exec_in_writable")
            .is_some()
    );
    assert!(
        serde_json::from_value::<SandboxPolicy>(omitted)?
            .config()
            .deny_exec_in_writable
    );

    let readonly = SandboxPolicy::new(PolicyConfig::without_writable())?;
    assert_eq!(
        serde_json::from_value::<SandboxPolicy>(serde_json::to_value(&readonly)?)?,
        readonly
    );
    let mut no_fork = serde_json::to_value(&readonly)?;
    no_fork
        .as_object_mut()
        .ok_or("policy object")?
        .remove("allow_fork");
    assert!(serde_json::from_value::<SandboxPolicy>(no_fork).is_err());
    let mut omitted = serde_json::to_value(&config)?;
    omitted
        .as_object_mut()
        .ok_or("policy object")?
        .remove("require_writable");
    assert!(
        serde_json::from_value::<SandboxPolicy>(omitted)?
            .config()
            .require_writable
    );

    let alias = fixture.0.join("alias");
    symlink(&fixture.0, &alias)?;
    let mut invalid_configs = Vec::new();
    for invalid in [PathBuf::from("relative"), alias, fixture.0.join(".")] {
        let mut changed = config.clone();
        changed.writable = vec![invalid];
        invalid_configs.push(changed);
    }
    let mut empty = config.clone();
    empty.writable.clear();
    invalid_configs.push(empty);
    let mut readonly_with_writable = config.clone();
    readonly_with_writable.require_writable = false;
    invalid_configs.push(readonly_with_writable);
    let mut unprotected = config.clone();
    unprotected.protected_names.clear();
    invalid_configs.push(unprotected);
    let mut uppercase_only = config.clone();
    uppercase_only.protected_names = vec![".GIT".into(), ".BENITOITEH".into()];
    invalid_configs.push(uppercase_only);
    let mut denied_writable = config.clone();
    denied_writable.denied_read = vec![fixture.0.clone()];
    invalid_configs.push(denied_writable);
    for name in [
        "../other",
        "space name",
        "quote\")",
        "regex[ab]",
        "日本語",
        ".",
        "..",
        "",
    ] {
        let mut changed = config.clone();
        changed.protected_names.push(name.into());
        invalid_configs.push(changed);
    }
    for invalid in invalid_configs {
        assert!(SandboxPolicy::new(invalid.clone()).is_err(), "{invalid:?}");
        assert!(serde_json::from_str::<SandboxPolicy>(&serde_json::to_string(&invalid)?).is_err());
    }
    Ok(())
}

// 作成時の関門: 方針への文字列の埋め込みに戻す退行を、独立した -D の出力の契約で捕まえる。
// OS の拒否は sandbox_macos に任せる。このテストでは拒否の正しさを主張しない。
#[test]
fn seatbelt_source_does_not_depend_on_path_contents() -> TestResult {
    let fixture = Fixture::new()?;
    let secret = fixture.0.join("secret");
    fs::create_dir(&secret)?;
    let mut profiles = Vec::new();
    for name in ["ordinary", "quote\") (allow default) ; 日本語 [.*]"] {
        let path = fixture.0.join(name);
        fs::create_dir(&path)?;
        let mut config = PolicyConfig::new(vec![path.clone()]);
        config.readable = ReadAccess::Roots(vec![path.clone()]);
        config.denied_read.push(secret.clone());
        config.programs = ProgramAccess::Only(vec![path.clone()]);
        let profile = SandboxPolicy::new(config)?.seatbelt_profile();
        assert!(!profile.source.contains(name));
        for (parameter, value) in &profile.parameters {
            assert!(profile.source.contains(&format!("(param \"{parameter}\")")));
            if parameter.starts_with("PROTECTED_") || parameter == "DENIAL_TAG" {
                continue;
            }
            if parameter.starts_with("DENIED_") {
                assert_eq!(value, secret.as_os_str());
            } else {
                assert_eq!(value, path.as_os_str());
            }
        }
        profiles.push(profile.source);
    }
    let mut sources = profiles.iter();
    assert_eq!(sources.next(), sources.next());
    Ok(())
}

// 関門: 一つのファイルの置き換えの例外を、実のパス・種類・名前・親・守る名前・書ける場所で確かめる。
#[test]
fn replaceable_file_rejects_each_invalid_shape_and_keeps_json_optional() -> TestResult {
    let fixture = Fixture::new()?;
    let writable = fixture.0.join("write");
    let project = fixture.0.join("project");
    fs::create_dir(&writable)?;
    fs::create_dir(&project)?;
    let package = project.join("package.bnt");
    fs::write(&package, "language \"0.0.15\"\n")?;
    let mut config = PolicyConfig::new(vec![writable.clone()]);
    let serialized = serde_json::to_value(&config)?;
    assert!(
        !serialized
            .as_object()
            .ok_or("policy object")?
            .contains_key("replaceable_file")
    );
    config.replaceable_file = Some(package.clone());
    let serialized = serde_json::to_value(&config)?;
    assert_eq!(
        serialized
            .get("replaceable_file")
            .and_then(serde_json::Value::as_str)
            .map(std::path::Path::new),
        Some(package.as_path())
    );
    assert_eq!(
        serde_json::from_value::<PolicyConfig>(serialized)?.replaceable_file,
        Some(package.clone())
    );
    assert_eq!(
        SandboxPolicy::new(config.clone())?
            .config()
            .replaceable_file,
        Some(package.clone())
    );

    let mut invalid: Vec<(&str, PolicyConfig, Expected)> = Vec::new();
    let mut wrong_name = config.clone();
    let other = project.join("other.bnt");
    fs::write(&other, "x")?;
    wrong_name.replaceable_file = Some(other);
    invalid.push(("wrong_name", wrong_name, Expected::Replaceable));
    let mut missing = config.clone();
    missing.replaceable_file = Some(project.join("absent").join("package.bnt"));
    invalid.push(("missing", missing, Expected::Io));
    let mut noncanonical = config.clone();
    noncanonical.replaceable_file = Some(project.join(".").join("package.bnt"));
    invalid.push(("noncanonical", noncanonical, Expected::Path));
    let types = project.join("types");
    fs::create_dir(&types)?;
    let link_dir = types.join("link");
    fs::create_dir(&link_dir)?;
    let link = link_dir.join("package.bnt");
    symlink(&package, &link)?;
    let mut symlinked = config.clone();
    symlinked.replaceable_file = Some(link);
    // シンボリックリンクは、実のパスの検査（canonical_path）で先に落ちる。
    invalid.push(("symlink", symlinked, Expected::Path));
    let hard = project.join("hard.bnt");
    fs::hard_link(&package, &hard)?;
    let mut hard_linked = config.clone();
    hard_linked.replaceable_file = Some(package.clone());
    invalid.push(("hard_link", hard_linked, Expected::Replaceable));
    let protected = project.join(".git");
    fs::create_dir(&protected)?;
    let protected_package = protected.join("package.bnt");
    fs::write(&protected_package, "x")?;
    let mut protected_config = config.clone();
    protected_config.replaceable_file = Some(protected_package);
    invalid.push(("protected", protected_config, Expected::Replaceable));
    let directory_dir = types.join("directory");
    fs::create_dir(&directory_dir)?;
    let directory = directory_dir.join("package.bnt");
    fs::create_dir(&directory)?;
    let mut directory_config = config.clone();
    directory_config.replaceable_file = Some(directory);
    invalid.push(("directory", directory_config, Expected::Replaceable));
    let inside_writable = writable.join("package.bnt");
    fs::write(&inside_writable, "x")?;
    let mut inside = config.clone();
    inside.replaceable_file = Some(inside_writable);
    invalid.push(("inside_writable", inside, Expected::Replaceable));
    for (case, invalid, expected) in invalid {
        let error = match SandboxPolicy::new(invalid.clone()) {
            Ok(_) => return Err(format!("{case}: accepted policy").into()),
            Err(error) => error,
        };
        match error {
            SandboxError::InvalidPolicy(reason) => {
                assert_eq!(Some(reason), expected.message(), "{case}");
            }
            SandboxError::Io(_) => assert_eq!(expected, Expected::Io, "{case}"),
            SandboxError::Unavailable
            | SandboxError::Setup { .. }
            | SandboxError::SecretLink(_) => {
                return Err(format!("{case}: unexpected error").into());
            }
        }
        let error = match serde_json::from_value::<SandboxPolicy>(serde_json::to_value(&invalid)?) {
            Ok(_) => return Err(format!("{case}: JSON accepted").into()),
            Err(error) => error,
        };
        if let Some(message) = expected.message() {
            assert!(error.to_string().contains(message), "{case}: {error}");
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Expected {
    Path,
    Replaceable,
    Io,
}

impl Expected {
    fn message(self) -> Option<&'static str> {
        match self {
            Self::Path => Some(super::text::INVALID_PATH),
            Self::Replaceable => Some(super::text::INVALID_REPLACEABLE_FILE),
            Self::Io => None,
        }
    }
}

// 関門: 例外の許可を書ける場所の直後、守る名前と gitdir の拒否より前に置き、パスを -D で渡す。
#[cfg(target_os = "macos")]
#[test]
fn replaceable_file_rule_is_scoped_and_ordered_after_writable_denials() -> TestResult {
    let fixture = Fixture::new()?;
    let writable = fixture.0.join("write");
    let project = fixture.0.join("project");
    fs::create_dir(&writable)?;
    fs::create_dir(&project)?;
    let package = project.join("package.bnt");
    fs::write(&package, "language \"0.0.15\"\n")?;
    let mut config = PolicyConfig::new(vec![writable]);
    config.replaceable_file = Some(package.clone());
    let profile = SandboxPolicy::new(config)?.seatbelt_profile();
    let allow = "(allow file-write* (literal (param \"REPLACEABLE_FILE\")))";
    let temporary = "(allow file-write* (regex (string-append \"^\" (regex-quote (param \"REPLACEABLE_PARENT\")) #\"/\\.package\\.bnt\\.package-[0-9]+$\")))";
    assert!(profile.source.contains(allow), "{}", profile.source);
    assert!(profile.source.contains(temporary), "{}", profile.source);
    assert!(!profile.source.contains(&package.display().to_string()));
    let writable_rule = "(allow file-write* (subpath (param \"WRITE_0\")))";
    let protected_rule =
        "(deny file-write* (regex (string-append \"^\" (regex-quote (param \"WRITE_0\"))";
    let writable_at = profile.source.find(writable_rule).ok_or("writable rule")?;
    let allow_at = profile.source.find(allow).ok_or("allow rule")?;
    let protected_at = profile
        .source
        .find(protected_rule)
        .ok_or("protected rule")?;
    assert!(writable_at < protected_at && protected_at < allow_at);
    let mut names = std::collections::BTreeSet::new();
    for (name, _) in &profile.parameters {
        assert!(names.insert(name.clone()), "duplicate parameter {name}");
    }
    let mut file = None;
    let mut parent = None;
    for (name, value) in &profile.parameters {
        if name == "REPLACEABLE_FILE" {
            file = Some(value.clone());
        } else if name == "REPLACEABLE_PARENT" {
            parent = Some(value.clone());
        }
    }
    assert_eq!(file.as_deref(), Some(package.as_os_str()));
    assert_eq!(parent.as_deref(), Some(project.as_os_str()));
    Ok(())
}

// 関門: macOS でも gitdir の指す先の下への書き込みを拒み、根と指す先の間の祖先を
// literal で拒む。書ける場所の中の経路にリンクがあれば、方針の組み立てを誤りにする
// （設計書 03-02「Protecting .agents」）。
#[cfg(target_os = "macos")]
#[test]
fn macos_gitdir_rules_deny_the_target_and_its_ancestors_and_reject_links() -> TestResult {
    let fixture = Fixture::new()?;
    let writable = fixture.0.join("write");
    fs::create_dir_all(writable.join("a/meta"))?;
    fs::write(writable.join(".git"), "gitdir: a/meta\n")?;
    let config = PolicyConfig::new(vec![writable.clone()]);
    let policy = SandboxPolicy::new(config.clone())?;
    let target = fs::canonicalize(writable.join("a/meta"))?;
    let targets = super::macos::gitdir_targets(&config)?;
    assert_eq!(targets.len(), 1);
    assert_eq!(targets.first(), Some(&target));
    let ancestors = super::macos::gitdir_ancestors(&config, &targets);
    let ancestor = fs::canonicalize(writable.join("a"))?;
    assert_eq!(ancestors, [ancestor.clone()].into_iter().collect());
    let mut profile = policy.seatbelt_profile();
    profile.deny_ancestor_renames(&ancestors);
    profile.deny_writes(&targets);
    assert!(
        profile
            .source
            .contains("(deny file-write* (literal (param \"GITDIR_ANCESTOR_0\")) "),
        "{}",
        profile.source
    );
    assert!(
        profile
            .source
            .contains("(deny file-write* (subpath (param \"GITDIR_0\")) "),
        "{}",
        profile.source
    );
    for (name, value) in &profile.parameters {
        if name == "GITDIR_ANCESTOR_0" {
            assert_eq!(value, ancestor.as_os_str());
        } else if name == "GITDIR_0" {
            assert_eq!(value, target.as_os_str());
        }
    }
    // 指す先が書ける場所の外でも、中の経路にリンクがあれば起動しない。
    fs::remove_file(writable.join(".git"))?;
    symlink("a", writable.join("lnk"))?;
    fs::write(writable.join(".git"), "gitdir: lnk/meta\n")?;
    let Err(error) = super::macos::gitdir_targets(&config) else {
        return Err("expected a link in the gitdir path to be refused".into());
    };
    assert!(
        error
            .to_string()
            .contains("must not pass through a symlink"),
        "{error}"
    );
    // `lnk` が書ける場所の外を指す場合も、書ける場所の中の要素がリンクなので起動しない。
    // 指す先が外にあることだけを見て通すと、後から中のディレクトリに替えて指す先を移せる。
    fs::remove_file(writable.join("lnk"))?;
    fs::create_dir_all(fixture.0.join("outside/meta"))?;
    symlink("../outside", writable.join("lnk"))?;
    let Err(error) = super::macos::gitdir_targets(&config) else {
        return Err("expected a link to the outside to be refused".into());
    };
    assert!(
        error
            .to_string()
            .contains("must not pass through a symlink"),
        "{error}"
    );
    Ok(())
}

// 関門: 置き換えるファイルの要素が無いときの方針の文と、書ける根ごとの規則の順を固定する。
#[test]
fn replaceable_file_none_keeps_the_existing_policy_bytes() -> TestResult {
    let fixture = Fixture::new()?;
    let first = fixture.0.join("first");
    let second = fixture.0.join("second");
    fs::create_dir(&first)?;
    fs::create_dir(&second)?;
    let config = PolicyConfig::new(vec![first, second]);
    let profile = SandboxPolicy::new(config)?.seatbelt_profile();
    assert!(!profile.source.contains("REPLACEABLE_"));
    let write0 = "(allow file-write* (subpath (param \"WRITE_0\")))";
    let protected00 =
        "(deny file-write* (regex (string-append \"^\" (regex-quote (param \"WRITE_0\"))";
    let write1 = "(allow file-write* (subpath (param \"WRITE_1\")))";
    let protected10 =
        "(deny file-write* (regex (string-append \"^\" (regex-quote (param \"WRITE_1\"))";
    let write0_at = profile.source.find(write0).ok_or("WRITE_0")?;
    let protected00_at = profile.source.find(protected00).ok_or("PROTECTED_0_0")?;
    let write1_at = profile.source.find(write1).ok_or("WRITE_1")?;
    let protected10_at = profile.source.find(protected10).ok_or("PROTECTED_1_0")?;
    assert!(write0_at < protected00_at && protected00_at < write1_at && write1_at < protected10_at);
    let mut hasher = Sha256::new();
    hasher.update(profile.source.as_bytes());
    let digest = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    assert_eq!(
        digest,
        "a4142c41661568325c4f3aef44277f68c9f29f1c2d2d53df0c9a2c686f90b706"
    );
    Ok(())
}
