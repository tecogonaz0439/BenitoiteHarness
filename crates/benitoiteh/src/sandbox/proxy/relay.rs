//! 一回の起動の中継の組み立てを、通常モードのシェルと制限モードの実行で共有する
//! （設計書 03-02「Network relay」）。

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use super::{NetworkGate, ProxyRun};
#[cfg(not(target_os = "linux"))]
use super::{ProxyServer, serve};
use crate::benitoite::bounds::Scope;
use crate::sandbox::{SandboxError, SandboxPolicy};

/// 中継の起動の失敗。`bash` は待ち受けの失敗を前と同じ道具の誤り（`ToolError::Io`）に保ち、
/// 乱数の失敗も前と同じ文で返すため、種類ごとに分けて受け取る（設計書 03-02「Network relay」）。
#[derive(Debug)]
pub enum RelayError {
    /// ループバックの待ち受けを作れなかった。
    Listener(io::Error),
    /// 合言葉の乱数を作れなかった。
    Random(getrandom::Error),
    /// 待ち受けの糸を起こせなかった。
    Serve(io::Error),
    /// 子に渡す方針を作れなかった。
    Policy(SandboxError),
}

impl fmt::Display for RelayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Listener(error) | Self::Serve(error) => write!(f, "{error}"),
            Self::Random(error) => write!(f, "{error}"),
            Self::Policy(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for RelayError {}

impl From<RelayError> for SandboxError {
    fn from(error: RelayError) -> Self {
        match error {
            RelayError::Listener(error) | RelayError::Serve(error) => Self::Io(error),
            RelayError::Random(error) => Self::Io(io::Error::other(error)),
            RelayError::Policy(error) => error,
        }
    }
}

/// 一回の起動の中継。断った記録を結果に添えるまで保つ。macOS では待ち受けもここで持つ。
/// 落とすときに起動が終わった印を立て、残った接続に尋ねさせない（設計書 03-02「Network relay」）。
pub struct Relay {
    /// 子と共有する中継の状態。断った記録を読むためにも使う。
    pub run: Arc<ProxyRun>,
    #[cfg(not(target_os = "linux"))]
    _server: ProxyServer,
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.run.finish();
    }
}

impl Relay {
    /// 中継の方式の方針を受け、OS ごとに待ち受けを用意し、子に渡す方針と URL を返す。
    /// `named` は利用者が確認した範囲の、全対象でない原子であり、この実行の間だけ、
    /// 覆う宛先を尋ねずに通す（設計書 03-02「Network relay」）。
    ///
    /// macOS では主のプロセスがループバックで待ち受け、方針でそのポートへの接続だけを許す。
    /// 待ち受けは手元のほかのプロセスからも届くので、呼び出しごとの合言葉を求める。
    /// Linux では名前空間の中で補助が待ち受ける（`PreparedSandbox::with_proxy`）。
    pub fn start(
        gate: &Arc<NetworkGate>,
        command: String,
        cwd: PathBuf,
        named: Vec<Scope>,
        policy: SandboxPolicy,
    ) -> Result<(SandboxPolicy, Self, String), RelayError> {
        #[cfg(target_os = "linux")]
        {
            let run = ProxyRun::with_named(Arc::clone(gate), command, cwd, named);
            let url = run.proxy_url(super::LINUX_PORT);
            Ok((policy, Self { run }, url))
        }
        #[cfg(not(target_os = "linux"))]
        {
            let (listeners, port) = loopback_listeners().map_err(RelayError::Listener)?;
            let mut random = [0_u8; 16];
            getrandom::fill(&mut random).map_err(RelayError::Random)?;
            let run = ProxyRun::with_token_and_named(
                Arc::clone(gate),
                command,
                cwd,
                named,
                format!("{:032x}", u128::from_ne_bytes(random)),
            );
            let mut config = policy.config().clone();
            config.network_proxy = false;
            config.allow_loopback_port = std::num::NonZeroU16::new(port);
            let policy = SandboxPolicy::new(config).map_err(RelayError::Policy)?;
            let url = run.proxy_url(port);
            let server = serve(listeners, Arc::clone(&run)).map_err(RelayError::Serve)?;
            Ok((
                policy,
                Self {
                    run,
                    _server: server,
                },
                url,
            ))
        }
    }
}

/// 子の環境にプロキシの変数を入れる。`NO_PROXY` は除く。受け継いだ例外で中継を飛ばすと、
/// つながらずに失敗するだけだからである（設計書 03-02「Network relay」）。
pub fn set_proxy_environment(env: &mut BTreeMap<OsString, OsString>, url: &str) {
    let url = OsString::from(url);
    for name in [
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
    ] {
        env.insert(name.into(), url.clone());
    }
    for name in ["NO_PROXY", "no_proxy"] {
        env.remove(std::ffi::OsStr::new(name));
    }
}

/// 同じ番号で、IPv4 と IPv6 のループバックの両方に待ち受けを作る。Seatbelt の `localhost:<番号>` の規則は
/// `127.0.0.1` と `::1` の両方への接続を許すので、片方だけを持つと、ほかのプロセスがもう片方の同じ番号で
/// 待ち受けたときに、中継を通らずにそこへ届く。IPv6 のループバックがない機械では、そこで待ち受ける
/// ものもないので、IPv4 だけでよい。
#[cfg(not(target_os = "linux"))]
fn loopback_listeners() -> std::io::Result<(Vec<std::net::TcpListener>, u16)> {
    let mut last = None;
    for _ in 0..16 {
        let v4 = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
        let port = v4.local_addr()?.port();
        match std::net::TcpListener::bind((std::net::Ipv6Addr::LOCALHOST, port)) {
            Ok(v6) => return Ok((vec![v4, v6], port)),
            Err(error) if error.kind() == std::io::ErrorKind::AddrNotAvailable => {
                return Ok((vec![v4], port));
            }
            // 同じ番号の IPv6 がほかで使われている。両方を閉じて別の番号で取り直す。
            Err(error) => last = Some(error),
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::from(std::io::ErrorKind::AddrInUse)))
}
