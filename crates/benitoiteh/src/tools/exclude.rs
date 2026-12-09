//! 実のパスで既定と追加の除外を判定する（設計書 01-03「Files not read」）。

use super::{ToolError, text};
use crate::config::{ReadConfig, paths::DataPaths};
use globset::{Glob, GlobMatcher};
use std::path::{Path, PathBuf};

/// 利用者とプロジェクトの設定が、既定の除外を減らせない規則。
#[derive(Clone, Debug)]
pub struct ExcludeRules {
    project: PathBuf,
    config: PathBuf,
    data: PathBuf,
    spill: PathBuf,
    additional: Vec<(String, GlobMatcher)>,
}

impl ExcludeRules {
    /// 存在しない設定ディレクトリも、存在する祖先の実のパスから固定する。
    pub fn new(
        project: &Path,
        paths: &DataPaths,
        spill: &Path,
        user: &ReadConfig,
        project_config: &ReadConfig,
    ) -> Result<Self, ToolError> {
        let mut additional = Vec::new();
        for pattern in user.exclude.iter().chain(&project_config.exclude) {
            let matcher = Glob::new(pattern)
                .map_err(|error| ToolError::Pattern(text::pattern(&error)))?
                .compile_matcher();
            additional.push((pattern.clone(), matcher));
        }
        Ok(Self {
            project: normalize_existing(project)?,
            config: normalize_existing(&paths.config_dir)?,
            data: normalize_existing(&paths.data_dir)?,
            spill: normalize_existing(spill)?,
            additional,
        })
    }

    /// 起動時の除外の型を保ち、相対の規則の基点だけを切り替える。
    pub fn rebased(&self, project: &Path) -> Self {
        let mut rules = self.clone();
        rules.project = project.into();
        rules
    }

    /// 開いたものの実のパスについて、除外の理由を返す。
    pub fn reason(&self, real_path: &Path) -> Option<String> {
        self.default_reason(real_path)
            .or_else(|| self.additional_reason(real_path))
    }

    fn default_reason(&self, real_path: &Path) -> Option<String> {
        for component in real_path.components() {
            let name = component.as_os_str().to_string_lossy();
            if secret_component(&name) {
                return Some(format!("{} ({name})", text::DEFAULT_SECRET));
            }
        }
        self.directory_reason(real_path)
    }

    fn directory_reason(&self, real_path: &Path) -> Option<String> {
        if !real_path.starts_with(&self.spill) {
            if real_path.starts_with(&self.config) {
                return Some(text::CONFIG_DIRECTORY.to_owned());
            }
            if real_path.starts_with(&self.data) {
                return Some(text::DATA_DIRECTORY.to_owned());
            }
        }
        None
    }

    fn additional_reason(&self, real_path: &Path) -> Option<String> {
        for (pattern, matcher) in &self.additional {
            for ancestor in real_path.ancestors() {
                let relative = ancestor.strip_prefix(&self.project).unwrap_or(ancestor);
                if matcher.is_match(ancestor)
                    || matcher.is_match(relative)
                    || ancestor
                        .file_name()
                        .is_some_and(|name| matcher.is_match(Path::new(name)))
                {
                    return Some(pattern.clone());
                }
            }
        }
        None
    }

    /// 診断の照合量を、絶対のパスの要素数と、設定した追加の除外の型の数から見積もる。
    ///
    /// パスの要素数の上限（32）は、これまでどおりプロジェクトからの相対の要素数で
    /// 判定する。量は、実際に `is_match` を呼ぶ回数を下回らない側に数える。
    ///
    /// - `additional_reason` は、絶対のパスの祖先をすべて回り、祖先ごとに、
    ///   絶対のパス・プロジェクトからの相対のパス・ファイル名の三通りを
    ///   `is_match` に掛ける。型ごとに最大 `3 × 祖先の数` 回である。
    /// - `default_reason` は、絶対のパスの要素を一度ずつ調べる。祖先の数は
    ///   要素の数以上なので、一つの祖先あたり既定の除外を一回として数える。
    /// - 一つの位置に同じ照合を当てる回数は、表示の判定（`diagnostic_hidden`）が
    ///   一度、`open_file` の `check_file` が一度、通常モードで範囲の根に当たら
    ///   ないパスの `open_file` の `reason` が一度、`line` または `content_hash`
    ///   の開き直しが二度（`check_file` と、通常モードの `reason`）である。
    ///   開き直しは `line` と `content_hash` のどちらか一方だけなので、合わせて
    ///   最大五度になる。
    ///
    /// 予算（100,000）は照合の量の上限であり、診断の件数の上限ではない。
    /// 浅いパスと多数の型の組み合わせでも、この見積もりが実際の照合を下回らない
    /// ようにする（設計書 04-01「Passing exit status and diagnostics」）。
    pub(crate) fn diagnostic_cost(&self, path: &Path) -> Option<usize> {
        let relative = path.strip_prefix(&self.project).unwrap_or(path);
        if relative.components().take(33).count() > 32 {
            return None;
        }
        // `ancestors` はパス自身と根までの祖先を返す。絶対のパスでは要素の数に
        // 根の分を足した数になる。`bounded_path` が要素の数を 256 に限るので、
        // ここでの飽和は起きない。
        let ancestors = path.components().count().saturating_add(1);
        // 一つの祖先について、追加の型ごとに最大三回の `is_match` を呼ぶ。
        // 既定の除外は要素ごとに一度調べるので、一つの祖先あたり一回と数える。
        let per_pass = self.additional.len().saturating_mul(3).saturating_add(1);
        // 表示の判定、`check_file`、通常モードの `open_file` の `reason`、
        // 開き直しの `check_file` と通常モードの `reason`。
        const PASSES: usize = 5;
        Some(ancestors.saturating_mul(per_pass).saturating_mul(PASSES))
    }

    /// 実のパスそのものに、既定と追加の除外を当てる。
    pub(crate) fn diagnostic_hidden(&self, path: &Path) -> bool {
        self.default_reason(path).is_some() || self.additional_reason(path).is_some()
    }

    /// 除外されていない親の直下の一要素だけを判定する。木の走査は除外した親へ降りない。
    pub(crate) fn reason_entry(&self, real_path: &Path) -> Option<String> {
        let name = real_path.file_name()?.to_string_lossy();
        if secret_component(&name) {
            return Some(format!("{} ({name})", text::DEFAULT_SECRET));
        }
        if !real_path.starts_with(&self.spill) {
            if real_path.starts_with(&self.config) {
                return Some(text::CONFIG_DIRECTORY.into());
            }
            if real_path.starts_with(&self.data) {
                return Some(text::DATA_DIRECTORY.into());
            }
        }
        let relative = real_path.strip_prefix(&self.project).unwrap_or(real_path);
        self.additional
            .iter()
            .find(|(_, matcher)| {
                matcher.is_match(real_path)
                    || matcher.is_match(relative)
                    || matcher.is_match(Path::new(name.as_ref()))
            })
            .map(|(pattern, _)| pattern.clone())
    }

    pub(super) fn descend(&self, real_path: &Path) -> bool {
        // data/ 自体の除外で spill/ への走査まで切らない（設計書 01-03「Files not read」）。
        self.reason(real_path).is_none()
            || (self.spill.starts_with(real_path)
                && !real_path
                    .components()
                    .any(|part| secret_component(&part.as_os_str().to_string_lossy())))
    }
}

/// 秘密を含みやすい名前か。道具の「読まないファイル」と、制限モードのサンドボックスの読ませない場所で
/// 同じ規則を使う（設計書 01-03「Files not read」、03-02「Restricted mode policy」）。
pub(crate) fn secret_component(name: &str) -> bool {
    (name == ".env" || name.starts_with(".env.")) && name != ".env.example" && name != ".env.sample"
        || [
            ".ssh",
            ".gnupg",
            ".aws",
            ".netrc",
            ".git-credentials",
            ".git",
        ]
        .contains(&name)
        || [".pem", ".key", ".p12", ".pfx"]
            .iter()
            .any(|ending| name.ends_with(ending))
        || ["id_rsa", "id_ecdsa", "id_ed25519"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
}

fn normalize_existing(path: &Path) -> Result<PathBuf, ToolError> {
    match std::fs::canonicalize(path) {
        Ok(path) => Ok(path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let parent = path.parent().ok_or(ToolError::OutsideScope)?;
            let name = path.file_name().ok_or(ToolError::OutsideScope)?;
            Ok(normalize_existing(parent)?.join(name))
        }
        Err(error) => Err(error.into()),
    }
}
