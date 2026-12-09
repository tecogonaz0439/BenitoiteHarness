//! テストが使う補助の実行ファイルを、Cargo のビルドの配置に依らずに探す。

use std::path::PathBuf;

/// テストの実行ファイルの祖先から、補助の実行ファイルを置いた成果物のディレクトリを返す。
///
/// Cargo 1.100 ではビルドの配置が変わり、テストの実行ファイルは
/// `target/<profile>/build/<package>/<hash>/out` の下に置かれる。古い配置では
/// `target/<profile>/deps`（対象の三つ組を指定したときは `target/<三つ組>/<profile>/deps`）
/// の下に置かれる。深さを決め打ちせず、名前が `build` か `deps` の祖先を見つけたら、
/// その親を成果物のディレクトリ（`target/<profile>` または
/// `target/<三つ組>/<profile>`）として止める。`sandbox-probe` があるかは呼び出し側で確かめる。
pub fn target_profile_dir() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let current = std::env::current_exe()?;
    for ancestor in current.ancestors().skip(1) {
        if ancestor
            .file_name()
            .is_some_and(|name| name == "build" || name == "deps")
        {
            let parent = ancestor
                .parent()
                .ok_or("the artifact directory has no parent")?;
            return Ok(parent.to_path_buf());
        }
    }
    Err("the artifact directory was not found above the test executable".into())
}

/// 成果物のディレクトリにある補助の実行ファイルのパスを返す。
pub fn artifact(name: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    Ok(target_profile_dir()?.join(name))
}
