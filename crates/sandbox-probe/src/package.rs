//! `package update` の下見で、処理系の代わりに決まった手順を行う探査（設計書 07-01「Safety property tests」）。
//!
//! 制限モードの Landlock は ELF のローダの実行を拒むので、動的リンクの bash・BusyBox は
//! 起動できない。静的にリンクするこの探査を処理系の代わりに起動する。探査は作業ディレクトリの
//! `.probe-steps` を読み、一行ずつ操作する。
//! 各行はタブで区切った `操作 引数...` で、操作の結果は、試験が渡した印のファイルに
//! `ok` か `error:<種類>` として書く。

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
#[cfg(target_os = "linux")]
use std::path::Path;
use std::time::Duration;

use super::text;

pub(super) fn run() -> io::Result<Option<u8>> {
    let steps = fs::read_to_string(text::PACKAGE_STEPS)?;
    for line in steps.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut fields = line.split('\t');
        let Some(operation) = fields.next() else {
            continue;
        };
        let args: Vec<&str> = fields.collect();
        match (operation, args.as_slice()) {
            ("write", [path, marker]) => record(marker, fs::write(path, b"x"))?,
            ("read", [path, marker]) => record(marker, fs::read(path).map(|_| ()))?,
            ("read-content", [path, marker]) => match fs::read(path) {
                Ok(bytes) => fs::write(marker, bytes)?,
                Err(error) => record_error(marker, &error)?,
            },
            #[cfg(target_os = "linux")]
            ("mkfifo", [path, marker]) => record(marker, mkfifo(path))?,
            #[cfg(not(target_os = "linux"))]
            ("mkfifo", [_, _]) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    text::PACKAGE_UNSUPPORTED,
                ));
            }
            ("open-write", [path, marker]) => {
                let result = OpenOptions::new()
                    .write(true)
                    .open(path)
                    .and_then(|mut file| file.write_all(b"x"));
                record(marker, result)?;
            }
            ("temp", [marker]) => {
                let name = format!(".package.bnt.package-{}", std::process::id());
                let result = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&name)
                    .and_then(|mut file| file.write_all(b"partial"));
                record(marker, result)?;
            }
            ("wait", [millis]) => {
                let Some(millis) = millis.parse::<u64>().ok() else {
                    return Err(invalid());
                };
                std::thread::sleep(Duration::from_millis(millis));
            }
            _ => return Err(invalid()),
        }
    }
    Ok(Some(0))
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, text::PACKAGE_STEPS_USAGE)
}

fn record(marker: &str, result: io::Result<()>) -> io::Result<()> {
    match result {
        Ok(()) => fs::write(marker, text::PACKAGE_OK),
        Err(error) => record_error(marker, &error),
    }
}

fn record_error(marker: &str, error: &io::Error) -> io::Result<()> {
    fs::write(marker, format!("{}{:?}", text::PACKAGE_ERROR, error.kind()))
}

#[cfg(target_os = "linux")]
fn mkfifo(path: &str) -> io::Result<()> {
    rustix::fs::mkfifoat(
        rustix::fs::CWD,
        Path::new(path),
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
    )
    .map_err(Into::into)
}
