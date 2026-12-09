//! マウントの順序と、起動前後に所有する資源を決める（設計書 03-02「Linux filesystem view」）。

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs::{self, OpenOptions};
use std::io;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use super::super::{PolicyConfig, SandboxError, SandboxPolicy, policy, text};

mod placeholders;
use placeholders::{Placeholder, Store};

pub(super) struct MountPlan {
    pub args: Vec<OsString>,
    pub cleanup: Cleanup,
}

#[derive(Default)]
pub(super) struct Cleanup {
    pub directories: Vec<PathBuf>,
    pub cover: Option<PathBuf>,
    placeholders: Vec<Placeholder>,
    pub retain_locks: bool,
}

impl Cleanup {
    pub fn finish(&mut self) -> Result<(), SandboxError> {
        let mut failure = None;
        self.directories.clear();
        for placeholder in self.placeholders.drain(..).rev() {
            if let Err(error) = placeholder.finish() {
                failure.get_or_insert(placeholders::failure(error));
            }
        }
        if let Some(path) = self.cover.take()
            && let Err(error) = fs::remove_file(path)
            && error.kind() != io::ErrorKind::NotFound
        {
            failure.get_or_insert(SandboxError::Io(error));
        }
        match failure {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        if self.retain_locks {
            // 回収を確認できない子の錠は、親のプロセスが終わるまで外さない。
            // （設計書 03-02「Linux filesystem view」）
            for placeholder in self.placeholders.drain(..) {
                placeholder.retain_lock();
            }
        }
    }
}

pub(super) fn build(
    policy: &SandboxPolicy,
    cwd: &Path,
    scratch: &Path,
    placeholders: &Path,
    stage: Option<&Path>,
) -> Result<MountPlan, SandboxError> {
    let config = policy.config();
    policy::reject_loopback_port(config)?;
    // S は方針の JSON に入れない。親だけが持ち、この準備で見え方に重ねる。
    match (stage, &config.replaceable_file) {
        (None, None) | (Some(_), Some(_)) => {}
        (None, Some(_)) => {
            return Err(SandboxError::InvalidPolicy(text::STAGE_REQUIRED));
        }
        (Some(_), None) => {
            return Err(SandboxError::InvalidPolicy(text::STAGE_UNEXPECTED));
        }
    }
    // 置き換えるファイルは、重ねる根の直下の `package.bnt` でなければならない。親が cwd と違う
    // 方針では、S を別の場所に重ねることになり、項目の重ねと Landlock の付与が食い違う。
    let replaceable_root = config.replaceable_file.as_deref().and_then(Path::parent);
    if let Some(root) = replaceable_root
        && root != cwd
    {
        return Err(SandboxError::InvalidPolicy(text::INVALID_REPLACEABLE_FILE));
    }
    if let Some(stage) = stage {
        let root =
            replaceable_root.ok_or(SandboxError::InvalidPolicy(text::INVALID_REPLACEABLE_FILE))?;
        validate_stage(stage, config, root)?;
    }
    let store = if config.writable.is_empty() {
        None
    } else {
        Some(Store::prepare(placeholders, &config.writable)?)
    };
    let mut plan = MountPlan {
        args: [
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
        .into_iter()
        .map(OsString::from)
        .collect(),
        cleanup: Cleanup::default(),
    };
    if !config.allow_ip {
        plan.args.push("--unshare-net".into());
    }
    plan.args
        .extend(["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc"].map(OsString::from));
    let mut roots = config.writable.clone();
    roots.sort();
    roots.dedup();
    for root in &roots {
        bind(&mut plan.args, "--bind", root, root);
    }
    let mut protected = BTreeSet::new();
    let mut gitdirs = BTreeSet::new();
    for root in &roots {
        for name in &config.protected_names {
            let path = root.join(name);
            let mut placeholder = store
                .as_ref()
                .ok_or(SandboxError::InvalidPolicy(text::EMPTY_WRITABLE))?
                .lock(path.clone())
                .map_err(placeholders::failure)?;
            policy::check_links(&path, &roots)?;
            if metadata(&path)?.is_none() {
                placeholder
                    .record_missing()
                    .map_err(placeholders::failure)?;
                plan.cleanup.directories.push(path);
            }
            plan.cleanup.placeholders.push(placeholder);
        }
    }
    for root in &roots {
        scan(policy, root, 1, &mut protected)?;
        if let Some(target) = super::super::policy::root_gitdir(root)? {
            policy::check_links(&target, &roots)?;
            let real = fs::canonicalize(&target).map_err(SandboxError::Io)?;
            // commondir と入れ子の .git ファイルの指す先は辿らない（実装プラン P0-07）。
            if roots.iter().any(|root| real.starts_with(root)) {
                gitdirs.insert(real);
            }
        }
    }
    // 入れ子の守る場所と gitdir の指す先の祖先を、書ける形のまま自分自身へ重ねてマウントの場所にする。
    // 祖先の名前の付け替えで守る場所をその位置から外し、空いた位置に新しい .git を作らせない
    // （rename(2) の EBUSY。設計書 03-02「Linux filesystem view」）。
    // 親が子より先に並ぶので、子の留めが親の留めに隠されない。
    let mut pinned = BTreeSet::new();
    for path in protected.iter().chain(&gitdirs) {
        policy::pin_ancestors(path, &roots, &mut pinned);
    }
    for path in &pinned {
        bind(&mut plan.args, "--bind", path, path);
    }
    for path in protected {
        bind(&mut plan.args, "--ro-bind", &path, &path);
    }
    for path in &plan.cleanup.directories {
        tmpfs(&mut plan.args, "555", path);
    }
    for path in gitdirs {
        bind(&mut plan.args, "--ro-bind", &path, &path);
    }
    // 段の場所 S を根に重ね、根の直下の package.bnt 以外の項目を読み取りだけで重ね直す。
    // 読ませない場所の覆いより前に置く。bubblewrap は重ねの元を元の名前空間のパスから取るので、
    // 覆いの後に重ねると、覆いが外れる（設計書 03-02「Linux filesystem view」）。
    if let (Some(stage), Some(replaceable)) = (stage, &config.replaceable_file) {
        let root = replaceable
            .parent()
            .ok_or(SandboxError::InvalidPolicy(text::INVALID_REPLACEABLE_FILE))?;
        bind(&mut plan.args, "--bind", stage, root);
        overlay_root_items(&mut plan.args, root)?;
    }
    let mut denied = config.denied_read.clone();
    denied.sort();
    denied.dedup();
    let mut outer = Vec::<PathBuf>::new();
    let mut files = Vec::new();
    for path in denied {
        policy::check_links(&path, &roots)?;
        if outer.iter().any(|parent| path.starts_with(parent)) {
            continue;
        }
        let Some(metadata) = metadata(&path)? else {
            continue;
        };
        if metadata.is_dir() {
            tmpfs(&mut plan.args, "000", &path);
        } else if metadata.is_file() {
            files.push(path.clone());
        } else {
            return Err(SandboxError::InvalidPolicy(text::INVALID_DENIED_TYPE));
        }
        outer.push(path);
    }
    if !files.is_empty() {
        let cover = create_cover(scratch, &roots)?;
        for path in files {
            bind(&mut plan.args, "--ro-bind", &cover, &path);
        }
        plan.cleanup.cover = Some(cover);
    }
    plan.args.push("--chdir".into());
    plan.args.push(cwd.as_os_str().to_owned());
    // 項目の一覧は、段の場所を重ねるときだけ大きく増える。そのときだけ、落とさずに起動できるかを
    // 見積もる。
    if stage.is_some() {
        let json = serde_json::to_string(policy).map_err(|error| SandboxError::Setup {
            stage: text::POLICY,
            detail: error.to_string(),
        })?;
        if let Err(error) = check_argument_budget(&plan.args, json.len()) {
            plan.cleanup.finish()?;
            return Err(error);
        }
    }
    Ok(plan)
}

/// 根の直下の項目を、`package.bnt` を除いて読み取りだけで重ねる。シンボリックリンクは同じ指す先へ
/// 作り直す。項目の一覧は親の側だけで作り、方針の JSON には入れない
/// （設計書 03-02「Linux filesystem view」）。
fn overlay_root_items(args: &mut Vec<OsString>, root: &Path) -> Result<(), SandboxError> {
    struct Item {
        name: OsString,
        link: Option<PathBuf>,
    }
    let mut items = Vec::new();
    for entry in fs::read_dir(root).map_err(SandboxError::Io)? {
        let entry = entry.map_err(SandboxError::Io)?;
        let name = entry.file_name();
        if name == OsStr::new("package.bnt") {
            continue;
        }
        let kind = entry.file_type().map_err(SandboxError::Io)?;
        let link = if kind.is_symlink() {
            Some(fs::read_link(entry.path()).map_err(SandboxError::Io)?)
        } else {
            None
        };
        items.push(Item { name, link });
    }
    items.sort_by(|left, right| left.name.cmp(&right.name));
    for item in items {
        let path = root.join(&item.name);
        if let Some(target) = item.link {
            args.extend([
                OsString::from("--symlink"),
                target.into_os_string(),
                path.into_os_string(),
            ]);
        } else {
            bind(args, "--ro-bind", &path, &path);
        }
    }
    Ok(())
}

/// 段の場所 S が、この起動だけの写しを置く場所として正しいか確かめる。実のパス、ディレクトリ、
/// 自分の所有で 700、書ける場所と置き換えるファイルの親（根）のどちらの下にもなくどちらも
/// 含まないこと、中が通常のファイル package.bnt だけで固いリンクが一つであることを見る。
fn validate_stage(
    stage: &Path,
    config: &PolicyConfig,
    replaceable_root: &Path,
) -> Result<(), SandboxError> {
    policy::canonical_path(stage)?;
    policy::directory(stage)?;
    let metadata = fs::symlink_metadata(stage).map_err(SandboxError::Io)?;
    if metadata.permissions().mode() & 0o7777 != 0o700
        || metadata.uid() != rustix::process::geteuid().as_raw()
        || config
            .writable
            .iter()
            .any(|root| stage.starts_with(root) || root.starts_with(stage))
        || stage.starts_with(replaceable_root)
        || replaceable_root.starts_with(stage)
    {
        return Err(SandboxError::InvalidPolicy(text::INVALID_STAGE));
    }
    let mut entries = fs::read_dir(stage).map_err(SandboxError::Io)?;
    let Some(entry) = entries.next() else {
        return Err(SandboxError::InvalidPolicy(text::INVALID_STAGE));
    };
    let entry = entry.map_err(SandboxError::Io)?;
    if entries.next().is_some() || entry.file_name() != OsStr::new("package.bnt") {
        return Err(SandboxError::InvalidPolicy(text::INVALID_STAGE));
    }
    let metadata = fs::symlink_metadata(entry.path()).map_err(SandboxError::Io)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.nlink() != 1 {
        return Err(SandboxError::InvalidPolicy(text::INVALID_STAGE));
    }
    Ok(())
}

/// Linux の execve に渡せる引数と環境の合計の上限。Linux はスタックの上限の 4 分の 1 を使い、
/// 6 MiB を超えず、32 ページ（4 KiB のページで 128 KiB）を下回らない
/// （Linux の `fs/exec.c` の `bprm_stack_limits`）。スタックの上限は `/proc/self/limits` から読み、
/// 数値でない（`unlimited` を含む）ときは 2 MiB とみなす。実際の上限は 6 MiB まで大きくなりうるが、
/// 小さく見積もるのは、項目を落とさずに起動を誤りにする安全側である。
fn argument_limit() -> usize {
    let stack = fs::read_to_string("/proc/self/limits")
        .ok()
        .and_then(|limits| {
            limits.lines().find_map(|line| {
                let rest = line.strip_prefix("Max stack size")?;
                let mut fields = rest.split_whitespace();
                let soft = fields.next()?;
                soft.parse::<u64>().ok()
            })
        });
    let limit = match stack {
        Some(stack) => {
            let quarter = stack / 4;
            quarter.clamp(128 * 1024, 6 * 1024 * 1024)
        }
        None => 2 * 1024 * 1024,
    };
    usize::try_from(limit).unwrap_or(2 * 1024 * 1024)
}

/// 一つの引数の上限。Linux の `MAX_ARG_STRLEN` は 32 ページである。
const MAX_ARGUMENT_BYTES: usize = 128 * 1024;
/// 引数の合計の見積もりに足す、補助のパス、処理系のパスと引数、環境のぶんの余裕。
const ARGUMENT_RESERVE: usize = 128 * 1024;

fn check_argument_budget(args: &[OsString], json_len: usize) -> Result<(), SandboxError> {
    check_argument_budget_with_limit(args, json_len, argument_limit())
}

/// 上限を超えたら、項目を落とさずに失敗させる。個々の引数が 128 KiB を超えるときも失敗させる。
fn check_argument_budget_with_limit(
    args: &[OsString],
    json_len: usize,
    limit: usize,
) -> Result<(), SandboxError> {
    if json_len >= MAX_ARGUMENT_BYTES {
        return Err(SandboxError::InvalidPolicy(text::POLICY_ARGUMENT_TOO_LARGE));
    }
    let mut total = json_len.saturating_add(1).saturating_add(8);
    for argument in args {
        if argument.len() >= MAX_ARGUMENT_BYTES {
            return Err(SandboxError::InvalidPolicy(text::TOO_MANY_ARGUMENTS));
        }
        total = total
            .saturating_add(argument.len())
            .saturating_add(1)
            .saturating_add(8);
    }
    total = total.saturating_add(ARGUMENT_RESERVE);
    if total > limit {
        return Err(SandboxError::InvalidPolicy(text::TOO_MANY_ARGUMENTS));
    }
    Ok(())
}

fn metadata(path: &Path) -> Result<Option<fs::Metadata>, SandboxError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(SandboxError::Io(error)),
    }
}

fn scan(
    policy: &SandboxPolicy,
    root: &Path,
    depth: u8,
    protected: &mut BTreeSet<PathBuf>,
) -> Result<(), SandboxError> {
    for entry in fs::read_dir(root).map_err(SandboxError::Io)? {
        let entry = entry.map_err(SandboxError::Io)?;
        let path = entry.path();
        let Some(metadata) = metadata(&path)? else {
            continue;
        };
        if policy
            .config()
            .protected_names
            .iter()
            .any(|name| entry.file_name().eq_ignore_ascii_case(name))
        {
            policy::check_links(&path, &policy.config().writable)?;
            protected.insert(path);
        } else if depth < 3 && metadata.is_dir() {
            // lstat の結果で辿るため、リンクの先の木を探索しない。
            scan(policy, &path, depth.saturating_add(1), protected)?;
        }
    }
    Ok(())
}

fn bind(args: &mut Vec<OsString>, kind: &str, from: &Path, to: &Path) {
    args.extend([
        OsString::from(kind),
        from.as_os_str().to_owned(),
        to.as_os_str().to_owned(),
    ]);
}

fn tmpfs(args: &mut Vec<OsString>, mode: &str, path: &Path) {
    args.extend([
        OsString::from("--perms"),
        OsString::from(mode),
        OsString::from("--tmpfs"),
        path.as_os_str().to_owned(),
        OsString::from("--remount-ro"),
        path.as_os_str().to_owned(),
    ]);
}

fn create_cover(scratch: &Path, writable: &[PathBuf]) -> Result<PathBuf, SandboxError> {
    policy::canonical_path(scratch)?;
    policy::directory(scratch)?;
    if writable.iter().any(|root| scratch.starts_with(root)) {
        return Err(SandboxError::InvalidPolicy(text::WRITABLE_COVER));
    }
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|error| SandboxError::Io(io::Error::other(error)))?;
    let nonce = u128::from_ne_bytes(random);
    let path = scratch.join(format!(".benitoiteh-cover-{nonce:032x}"));
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o000)
        .open(&path)
        .map_err(SandboxError::Io)?;
    let checked = file.metadata().and_then(|metadata| {
        if metadata.is_file() && metadata.len() == 0 && metadata.permissions().mode() & 0o7777 == 0
        {
            Ok(())
        } else {
            Err(io::Error::other(text::INVALID_COVER))
        }
    });
    if let Err(error) = checked {
        let _cleanup = fs::remove_file(&path);
        return Err(SandboxError::Io(error));
    }
    Ok(path)
}

#[cfg(test)]
mod tests;
