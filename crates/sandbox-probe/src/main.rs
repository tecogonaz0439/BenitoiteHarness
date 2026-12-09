//! OS の拒否を終了状態で返すテスト用の探査（設計書 07-01「Safety property tests」、実装プラン P0-04）。

mod package;
mod process;
mod text;

use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, BufRead, Read, Write};
use std::net::TcpStream;
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixDatagram, UnixStream};
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use rustix::io::{FdFlags, fcntl_getfd, fcntl_setfd};

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let Some((operation, rest)) = args.split_first() else {
        eprintln!("{}", text::USAGE);
        return ExitCode::from(2);
    };
    let result = run(operation, rest);
    let code = match result {
        Ok(Some(code)) => code,
        Ok(None) => {
            eprintln!("{}", text::USAGE);
            2
        }
        Err(error) => {
            eprintln!(
                "{}: {:?}: {error}",
                operation.to_string_lossy(),
                error.kind()
            );
            if error.raw_os_error().is_some_and(|code| {
                code == rustix::io::Errno::PERM.raw_os_error()
                    || code == rustix::io::Errno::ACCESS.raw_os_error()
            }) {
                10
            } else if operation == "hardlink"
                && error.raw_os_error() == Some(rustix::io::Errno::XDEV.raw_os_error())
            {
                // ハードリンクの EXDEV だけを区別し、ほかの操作の終了状態を保つ。
                // （実装プラン P2-02「作るもの」）
                14
            } else {
                11
            }
        }
    };
    ExitCode::from(code)
}

fn run(operation: &OsStr, args: &[OsString]) -> io::Result<Option<u8>> {
    let Some(operation) = operation.to_str() else {
        return Ok(None);
    };
    match (operation, args) {
        ("with-ctty", [pts, separator, program, rest @ ..]) if separator == "--" => {
            rustix::process::setsid()?;
            let terminal = File::options().read(true).write(true).open(pts)?;
            rustix::process::ioctl_tiocsctty(&terminal)?;
            // 対照では同じ制御端末を保つ。本番の起動を包む場合は __session が
            // さらに setsid して切り離す（設計書 03-02「Detaching from the terminal」）。
            let status = Command::new(program)
                .args(rest)
                .env_clear()
                .envs(std::env::vars_os())
                .status()?;
            drop(terminal);
            return Ok(Some(
                status
                    .code()
                    .and_then(|code| u8::try_from(code).ok())
                    .unwrap_or(12),
            ));
        }
        ("query-output", [stdout_bytes, stderr_bytes, delay_ms]) => {
            let parse = |value: &OsString| -> io::Result<u64> {
                value
                    .to_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))
            };
            io::copy(
                &mut io::repeat(b'x').take(parse(stdout_bytes)?),
                &mut io::stdout(),
            )?;
            io::copy(
                &mut io::repeat(b'e').take(parse(stderr_bytes)?),
                &mut io::stderr(),
            )?;
            std::thread::sleep(std::time::Duration::from_millis(parse(delay_ms)?));
            Ok(())
        }
        ("environment", []) => {
            for (name, value) in std::env::vars() {
                writeln!(io::stdout(), "{name}={value}")?;
            }
            Ok(())
        }
        ("tty-open", []) => {
            return Ok(Some(match File::open("/dev/tty") {
                Ok(_) => 0,
                Err(error)
                    if error.raw_os_error() == Some(rustix::io::Errno::NXIO.raw_os_error()) =>
                {
                    15
                }
                Err(error) => {
                    eprintln!("tty-open: {:?}: {error}", error.kind());
                    16
                }
            }));
        }
        ("tty-write", []) => File::options()
            .write(true)
            .open("/dev/tty")?
            .write_all(b"sandbox-probe-tty\n"),
        ("tty-ioctl", []) => rustix::termios::tcgetattr(File::open("/dev/tty")?)
            .map(|_| ())
            .map_err(Into::into),
        ("read", [path]) => fs::read(path).map(|_| ()),
        ("read-dir", [path]) => fs::read_dir(path).map(|_| ()),
        ("wait-line", [next, rest @ ..]) => {
            writeln!(io::stdout(), "{}", text::READY)?;
            io::stdout().flush()?;
            io::stdin().lock().read_line(&mut String::new())?;
            return run(next, rest);
        }
        ("wait-stdin", []) => {
            // 親はマウントの準備完了を見てから、EOF で子の終了を指示する。
            writeln!(io::stdout(), "{}", text::READY)?;
            io::stdout().flush()?;
            io::stdin().read_to_end(&mut Vec::new()).map(|_| ())
        }
        ("write", [path]) => fs::write(path, b"sandbox-probe\n"),
        ("write-pid-and-wait-stop", [pid_file, marker]) => {
            fs::write(pid_file, std::process::id().to_string())?;
            let stdin = rustix::stdio::stdin();
            // 準備の段で親が送った、目的のプログラムの標準入力の記述子（`S`）を先に読む。
            // 読まずに待つと、止める合図より先にこの一字を読んでしまう。
            let mut first = [0_u8];
            loop {
                match rustix::io::read(stdin, &mut first) {
                    Err(rustix::io::Errno::INTR) => continue,
                    Ok(1) if first.first() == Some(&b'S') => break,
                    _ => {
                        fs::write(marker, b"no-stdin")?;
                        return Ok(Some(41));
                    }
                }
            }
            // 親の照合を `L` でない一字で失敗させ、止める合図を待つ。読めた字を印に残し、
            // `K` を読んだときだけ決まった終了状態で終わる（設計書 07-01「Safety property tests」）。
            if rustix::io::write(stdin, b"X")? != 1 {
                return Err(io::Error::from(io::ErrorKind::WriteZero));
            }
            rustix::net::sockopt::set_socket_timeout(
                stdin,
                rustix::net::sockopt::Timeout::Recv,
                Some(std::time::Duration::from_secs(10)),
            )?;
            let mut byte = [0_u8];
            let read = loop {
                match rustix::io::read(stdin, &mut byte) {
                    Err(rustix::io::Errno::INTR) => continue,
                    result => break result,
                }
            };
            let code = match read {
                Ok(1) if byte.first() == Some(&b'K') => {
                    fs::write(marker, b"K")?;
                    137
                }
                Ok(_) => {
                    fs::write(marker, b"not-K")?;
                    42
                }
                Err(_) => {
                    fs::write(marker, b"no-stop")?;
                    43
                }
            };
            return Ok(Some(code));
        }
        ("write-with-parents", [path]) => {
            // マウントの場所を外から消した後は親もなくなるので、作り直してから書く。
            // 錠を無視した場合の塞ぎの消失を確かめる（実装プラン P2-03）。
            let path = std::path::Path::new(path);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(path, b"sandbox-probe\n")
        }
        ("mkdir", [path]) => fs::create_dir(path),
        ("remove-file", [path]) => fs::remove_file(path),
        ("remove-dir", [path]) => fs::remove_dir(path),
        ("rename", [from, to]) => fs::rename(from, to),
        ("hardlink", [from, to]) => fs::hard_link(from, to),
        #[cfg(target_os = "linux")]
        ("caps", []) => {
            let status = fs::read_to_string("/proc/self/status")?;
            let mut stdout = io::stdout().lock();
            for line in status.lines().filter(|line| {
                text::CAPABILITY_FIELDS
                    .iter()
                    .any(|field| line.starts_with(field))
            }) {
                writeln!(stdout, "{line}")?;
            }
            Ok(())
        }
        #[cfg(target_os = "linux")]
        ("umount", [path]) => {
            rustix::mount::unmount(path, rustix::mount::UnmountFlags::empty()).map_err(Into::into)
        }
        #[cfg(target_os = "linux")]
        ("bind-mount", [from, to]) => rustix::mount::mount_bind(from, to).map_err(Into::into),
        ("unix-connect", [path]) => UnixStream::connect(path).map(|_| ()),
        ("unix-dgram-send", [path]) => UnixDatagram::unbound()?.send_to(b"probe", path).map(|_| ()),
        ("tcp-connect", [address]) => {
            let Some(address) = address.to_str() else {
                return Ok(None);
            };
            TcpStream::connect(address).map(|_| ())
        }
        // HTTPS_PROXY を読み、その中継へ CONNECT <host:port> を送る。200 の応答の頭を読んだら、
        // トンネルの中へ GET を書いて宛先の応答を写す。制限モードで起動したプログラムが同じ中継を
        // 使い、CONNECT のトンネルが宛先まで届くことを確かめる（設計書 03-02「Network relay」）。
        // 二つ目の引数が `no-auth` のときは、プロキシの URL の利用者の情報を送らずに接続し、
        // macOS の合言葉のない要求が 407 になることを確かめる。
        ("proxy-connect", args) if (1..=2).contains(&args.len()) => {
            let Some(host_port) = args.first().and_then(|arg| arg.to_str()) else {
                return Ok(None);
            };
            let without_credentials = args.get(1).is_some_and(|arg| arg == "no-auth");
            let proxy = std::env::var("HTTPS_PROXY")
                .or_else(|_| std::env::var("https_proxy"))
                .map_err(|_| io::Error::new(io::ErrorKind::NotFound, "HTTPS_PROXY is not set"))?;
            let endpoint = proxy
                .strip_prefix("http://")
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "proxy URL"))?;
            let (credentials, endpoint) = match endpoint.rsplit_once('@') {
                Some((credentials, endpoint)) => (Some(credentials), endpoint),
                None => (None, endpoint),
            };
            let mut stream = TcpStream::connect(endpoint)?;
            let authorization = credentials
                .filter(|_| !without_credentials)
                .map(|credentials| {
                    format!(
                        "Proxy-Authorization: Basic {}\r\n",
                        base64(credentials.as_bytes())
                    )
                })
                .unwrap_or_default();
            write!(
                stream,
                "CONNECT {host_port} HTTP/1.1\r\nHost: {host_port}\r\n{authorization}\r\n"
            )?;
            stream.set_read_timeout(Some(std::time::Duration::from_secs(10)))?;
            let mut response = Vec::new();
            let mut chunk = [0_u8; 1024];
            while !response.windows(4).any(|window| window == b"\r\n\r\n") {
                match stream.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(count) => {
                        response.extend_from_slice(chunk.get(..count).unwrap_or_default());
                    }
                    Err(error) => return Err(error),
                }
            }
            // 中継がトンネルを開いたときだけ、その中へ通常の要求を書く。断られたときは
            // 応答の残りを読むだけになる。`Host` は 80 以外のポートを含める。
            if response.starts_with(b"HTTP/1.1 200") {
                let host = match host_port.rsplit_once(':') {
                    Some((host, "80")) => host,
                    _ => host_port,
                };
                write!(
                    stream,
                    "GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
                )?;
            }
            std::io::Read::read_to_end(&mut stream, &mut response)?;
            std::io::stdout().write_all(&response)
        }
        // 手元のポートへ要求をそのまま送り、応答を標準出力に写す（通信の中継の確かめ）。
        ("http-exchange", [port, request]) => {
            let Some(port) = port.to_str().and_then(|port| port.parse::<u16>().ok()) else {
                return Ok(None);
            };
            let mut stream = TcpStream::connect(("127.0.0.1", port))?;
            stream.write_all(request.as_encoded_bytes())?;
            stream.shutdown(std::net::Shutdown::Write)?;
            let mut response = Vec::new();
            std::io::Read::read_to_end(&mut stream, &mut response)?;
            std::io::stdout().write_all(&response)
        }
        ("socketpair", []) => UnixStream::pair().map(|_| ()),
        ("available-parallelism", []) => std::thread::available_parallelism().map(|_| ()),
        ("socketpair-send", [path]) => {
            let address = rustix::net::SocketAddrUnix::new(path)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
            probe_socketpair_send(
                rustix::net::SocketType::STREAM,
                &address,
                cfg!(not(target_os = "linux")),
            )?;
            #[cfg(target_os = "linux")]
            probe_socketpair_send(rustix::net::SocketType::SEQPACKET, &address, true)?;
            #[cfg(not(target_os = "linux"))]
            probe_socketpair_send(rustix::net::SocketType::DGRAM, &address, false)?;
            Ok(())
        }
        ("package", _) => return package::run(),
        #[cfg(target_os = "linux")]
        ("socketpair-dgram", []) => rustix::net::socketpair(
            rustix::net::AddressFamily::UNIX,
            rustix::net::SocketType::DGRAM,
            rustix::net::SocketFlags::CLOEXEC,
            None,
        )
        .map(|_| ())
        .map_err(Into::into),
        ("fd-open", [number]) => return descriptor(number),
        ("exec", [program, rest @ ..]) => {
            let status = Command::new(program).args(rest).status()?;
            let code = if status.success() { 0 } else { 12 };
            eprintln!(
                "{operation}: {}",
                if code == 0 {
                    text::OK
                } else {
                    text::CHILD_FAILED
                }
            );
            return Ok(Some(code));
        }
        ("spawn-with-fd", [path, separator, program, rest @ ..]) if separator == "--" => {
            // 印の変更をテストの本体から隔離して、並行する別の子へ記述子が漏れるのを防ぐ。
            let file = File::open(path)?;
            let flags = fcntl_getfd(&file)?;
            fcntl_setfd(&file, flags & !FdFlags::CLOEXEC)?;
            let status = Command::new(program)
                .args(rest)
                .stdin(std::process::Stdio::inherit())
                .env("PROBE_FD", file.as_raw_fd().to_string())
                .status()?;
            // file は子の終了まで保持する。
            drop(file);
            let code = status
                .code()
                .and_then(|code| u8::try_from(code).ok())
                .unwrap_or(12);
            eprintln!(
                "{operation}: {}",
                if code == 0 {
                    text::OK
                } else {
                    text::CHILD_FAILED
                }
            );
            return Ok(Some(code));
        }
        _ => return process::run(operation, args),
    }?;
    eprintln!("{operation}: {}", text::OK);
    Ok(Some(0))
}

fn descriptor(number: &OsStr) -> io::Result<Option<u8>> {
    let Some(number) = number.to_str().and_then(|value| value.parse::<u32>().ok()) else {
        return Ok(None);
    };
    #[cfg(target_os = "macos")]
    let path = PathBuf::from(format!("/dev/fd/{number}"));
    #[cfg(not(target_os = "macos"))]
    let path = PathBuf::from(format!("/proc/self/fd/{number}"));
    match fs::metadata(path) {
        Ok(_) => {
            eprintln!("fd-open: {}", text::OK);
            Ok(Some(0))
        }
        // macOS の /dev/fd は、閉じた番号の stat に ENOENT でなく EBADF を返す。
        // Linux の /proc/self/fd と同じ終了状態に揃える（実装プラン P0-04「作るもの」）。
        Err(error)
            if error.kind() == io::ErrorKind::NotFound
                || error.raw_os_error() == Some(rustix::io::Errno::BADF.raw_os_error()) =>
        {
            eprintln!("fd-open: {}: {:?}", text::FD_CLOSED, error.kind());
            Ok(Some(13))
        }
        Err(error) => Err(error),
    }
}

fn probe_socketpair_send(
    kind: rustix::net::SocketType,
    address: &rustix::net::SocketAddrUnix,
    allow_local_delivery: bool,
) -> io::Result<()> {
    // Linux では SOCK_NONBLOCK と SOCK_CLOEXEC を付けても対の相手へしか送れないことを確かめる
    // （設計書 03-02「Policy elements」）。macOS には SocketFlags::CLOEXEC/NONBLOCK がない。
    #[cfg(target_os = "linux")]
    let flags = rustix::net::SocketFlags::CLOEXEC | rustix::net::SocketFlags::NONBLOCK;
    #[cfg(not(target_os = "linux"))]
    let flags = rustix::net::SocketFlags::empty();
    let (left, right) =
        rustix::net::socketpair(rustix::net::AddressFamily::UNIX, kind, flags, None)?;
    if rustix::net::connect(&left, address).is_ok() {
        return Err(io::Error::other(text::SOCKETPAIR_CONNECT_ALLOWED));
    }
    if let Ok(sent) = rustix::net::sendto(&left, b"probe", rustix::net::SendFlags::empty(), address)
    {
        if !allow_local_delivery {
            return Err(io::Error::other(text::SOCKETPAIR_SEND_REDIRECTED));
        }
        // 接続済みの対は msg_name を無視し、対の相手にだけ届く（macOS STREAM / Linux SEQPACKET）。
        let mut peer = UnixStream::from(right);
        peer.set_nonblocking(true)?;
        let mut buf = [0_u8; 8];
        let received = peer.read(&mut buf)?;
        if received != sent {
            return Err(io::Error::other(text::SOCKETPAIR_SEND_REDIRECTED));
        }
    }
    Ok(())
}

/// 中継の合言葉の照合に使う Basic の符号化（RFC 4648）。
fn base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let symbol = |index: u32| {
        TABLE
            .get(usize::try_from(index & 63).unwrap_or_default())
            .copied()
            .map_or('=', char::from)
    };
    let mut output = String::new();
    for chunk in input.chunks(3) {
        let first = chunk.first().copied().unwrap_or_default();
        let second = chunk.get(1).copied().unwrap_or_default();
        let third = chunk.get(2).copied().unwrap_or_default();
        let value = u32::from(first) << 16 | u32::from(second) << 8 | u32::from(third);
        output.push(symbol(value >> 18));
        output.push(symbol(value >> 12));
        output.push(if chunk.len() > 1 {
            symbol(value >> 6)
        } else {
            '='
        });
        output.push(if chunk.len() > 2 { symbol(value) } else { '=' });
    }
    output
}
