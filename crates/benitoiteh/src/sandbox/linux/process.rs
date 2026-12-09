//! 子の終了を確認するまでマウントの場所を保持する（設計書 03-02「Linux filesystem view」）。

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, IoSlice, PipeWriter, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Output, Stdio};

use super::availability::validated_bubblewrap;
use super::mounts::{self, Cleanup};
use crate::sandbox::run::StopSignal;
use crate::sandbox::{SandboxCommand, SandboxError, SandboxStdin, policy, text};

/// 起動するプログラムと引数、および Linux の後始末の所有権。
///
/// 起動したスレッドは子の終了まで生存させること。`--die-with-parent` は
/// プロセス全体でなく、起動したスレッドが終わったときにも働く。
pub struct PreparedSandbox {
    command: Command,
    inherited: Option<UnixStream>,
    cleanup: Cleanup,
    control: UnixStream,
    stdin: Option<PipeWriter>,
    proxy: Option<std::sync::Arc<crate::sandbox::proxy::ProxyRun>>,
}

/// 終了を待った後にだけ、塞ぐための空のディレクトリと覆いを片付ける子。
///
/// `Drop` は制御ソケットを閉じて停止を要求するが、子を待たず、後始末もしない。
/// 中のプロセスが動いている間の
/// `rmdir` はマウントを外しうるためである（設計書 03-02）。必ず wait すること。
/// 回収せずに落とすと、場所の錠は親プロセスが終わるまで保持する。
pub struct SandboxChild {
    child: Child,
    cleanup: Cleanup,
    control: UnixStream,
    stdin: Option<PipeWriter>,
    /// 子が終わるまで受け付ける中継。落とすと受け付けをやめる。
    proxy: Option<crate::sandbox::proxy::ProxyServer>,
}

impl SandboxCommand {
    /// 既定の `/usr/bin/bwrap` での起動を準備する。
    /// `scratch` は、秘密のファイルを覆う空のファイルを置く、書ける場所の外のディレクトリ。
    /// `placeholders` は、書ける場所の外の、利用者だけが使える錠と記録のディレクトリ。
    pub fn prepare(
        &self,
        helper: &Path,
        scratch: &Path,
        placeholders: &Path,
    ) -> Result<PreparedSandbox, SandboxError> {
        self.prepare_with_bubblewrap(
            Path::new(crate::sandbox::DEFAULT_BUBBLEWRAP),
            helper,
            scratch,
            placeholders,
        )
    }

    /// 指定された `bwrap` のパスで起動を準備する。
    pub fn prepare_with_bubblewrap(
        &self,
        bwrap: &Path,
        helper: &Path,
        scratch: &Path,
        placeholders: &Path,
    ) -> Result<PreparedSandbox, SandboxError> {
        self.prepare_with_bubblewrap_and_stage(bwrap, helper, scratch, placeholders, None)
    }

    /// 段の場所 S を根に重ねる起動を準備する。S は方針の JSON に入れず、この引数だけで渡す。
    /// 方針の `replaceable_file` と S の片方だけがあるときは、`mounts::build` が誤りにする
    /// （設計書 03-02「Linux filesystem view」）。
    pub fn prepare_with_bubblewrap_and_stage(
        &self,
        bwrap: &Path,
        helper: &Path,
        scratch: &Path,
        placeholders: &Path,
        stage: Option<&Path>,
    ) -> Result<PreparedSandbox, SandboxError> {
        let bwrap = validated_bubblewrap(bwrap, &self.policy.config().writable)?;
        policy::canonical_path(&self.program)?;
        policy::canonical_path(&self.cwd)?;
        policy::directory(&self.cwd)?;
        policy::canonical_path(helper)?;
        if self
            .policy
            .config()
            .writable
            .iter()
            .any(|root| helper.starts_with(root))
        {
            return Err(SandboxError::InvalidPolicy(text::WRITABLE_HELPER));
        }
        let json = serde_json::to_string(&self.policy).map_err(|error| SandboxError::Setup {
            stage: text::POLICY,
            detail: error.to_string(),
        })?;
        let (control, inherited) = UnixStream::pair().map_err(SandboxError::Io)?;
        let plan = mounts::build(&self.policy, &self.cwd, scratch, placeholders, stage)?;
        let mut command = Command::new(&bwrap);
        command
            .args(plan.args)
            .arg("--")
            .arg(helper)
            .arg("__sandbox")
            .arg(json)
            .arg("--")
            .arg(&self.program)
            .args(&self.args);
        let command = self.configure(command)?;
        let mut prepared = PreparedSandbox {
            command,
            inherited: Some(inherited),
            cleanup: plan.cleanup,
            control,
            stdin: None,
            proxy: None,
        };
        let (target_stdin, stdin): (OwnedFd, _) = match self.stdin {
            SandboxStdin::Null => (
                File::open("/dev/null").map_err(SandboxError::Io)?.into(),
                None,
            ),
            SandboxStdin::Inherit => (
                rustix::io::fcntl_dupfd_cloexec(rustix::stdio::stdin(), 3)
                    .map_err(|e| SandboxError::Io(e.into()))?,
                None,
            ),
            SandboxStdin::Piped => {
                let (reader, writer) = io::pipe().map_err(SandboxError::Io)?;
                (reader.into(), Some(writer))
            }
        };
        send_stdin(&prepared.control, &target_stdin).map_err(SandboxError::Io)?;
        prepared.stdin = stdin;
        Ok(prepared)
    }
}

impl PreparedSandbox {
    /// 包むプログラムに渡す、固定の bubblewrap のパス。
    pub fn get_program(&self) -> &OsStr {
        self.command.get_program()
    }

    /// 包むプログラムに渡す、マウントと補助のプロセスの引数。
    pub fn get_args(&self) -> impl Iterator<Item = &OsStr> {
        self.command.get_args()
    }

    /// 子を起動し、後始末の所有権を子に移す。
    pub fn spawn(self) -> Result<SandboxChild, SandboxError> {
        self.spawn_wrapped_inner(None)
    }

    /// 呼び出し元が作ったラッパーを起動し、その終了まで後始末を保留する。
    /// ラッパーは `get_program`・`get_args` の子を起動し、子の終了まで待つこと。
    /// 標準入力は渡された制御ソケットのまま子へ受け継がせること。
    pub fn spawn_wrapped(self, wrapper: Command) -> Result<SandboxChild, SandboxError> {
        self.spawn_wrapped_inner(Some(wrapper))
    }

    fn spawn_wrapped_inner(
        mut self,
        wrapper: Option<Command>,
    ) -> Result<SandboxChild, SandboxError> {
        if let Some(wrapper) = wrapper {
            self.command = wrapper;
        }
        if let Some(inherited) = self.inherited.take() {
            self.command.stdin(Stdio::from(OwnedFd::from(inherited)));
        }
        let mut control = self.control.try_clone().map_err(SandboxError::Io)?;
        let spawned = self.command.spawn();
        self.command.stdin(Stdio::null());
        match spawned {
            Ok(child) => {
                self.cleanup.retain_locks = true;
                let proxy = match self.proxy.take() {
                    Some(run) => {
                        let server = receive_listener(&control)
                            .and_then(|listener| crate::sandbox::proxy::serve(vec![listener], run));
                        match server {
                            Ok(server) => Some(server),
                            Err(error) => {
                                // 中継を起こせないまま子を走らせない。補助に止める合図を送り、
                                // 回収してから道具の誤りにする（設計書 03-02「Network relay」）。
                                // 合図を送れないのは、子がすでに終わったときである。
                                drop(control.write_all(b"K"));
                                drop(self.stdin.take());
                                let output = match child.wait_with_output() {
                                    Ok(output) => output,
                                    Err(wait_error) => return Err(SandboxError::Io(wait_error)),
                                };
                                self.cleanup.finish()?;
                                return Err(SandboxError::Io(listener_failure(
                                    error,
                                    &output.stderr,
                                )));
                            }
                        }
                    }
                    None => None,
                };
                Ok(SandboxChild {
                    child,
                    cleanup: std::mem::take(&mut self.cleanup),
                    control,
                    stdin: self.stdin.take(),
                    proxy,
                })
            }
            Err(error) => {
                self.cleanup.finish()?;
                Err(SandboxError::Io(error))
            }
        }
    }

    /// 通信を中継にだけ通す方針で、補助が渡す待ち受けに、この中継をつなぐ（設計書 03-02「Network relay」）。
    pub fn with_proxy(mut self, run: std::sync::Arc<crate::sandbox::proxy::ProxyRun>) -> Self {
        self.proxy = Some(run);
        self
    }

    /// 実行の部分が出力を読み続けられるよう、パイプを設定する。
    pub(crate) fn capture_output(&mut self) {
        self.command.stdout(Stdio::piped()).stderr(Stdio::piped());
    }

    /// 標準出力と標準エラー出力を回収し、終了後に片付ける。
    pub fn output(mut self) -> Result<Output, SandboxError> {
        self.command.stdout(Stdio::piped()).stderr(Stdio::piped());
        self.spawn()?.wait_with_output()
    }

    /// ラッパーの標準出力と標準エラー出力を回収し、終了後に片付ける。
    pub fn output_wrapped(self, mut wrapper: Command) -> Result<Output, SandboxError> {
        wrapper.stdout(Stdio::piped()).stderr(Stdio::piped());
        self.spawn_wrapped(wrapper)?.wait_with_output()
    }
}

impl Drop for PreparedSandbox {
    fn drop(&mut self) {
        // まだ起動していないので、親が作った覆いだけは消せる。
        // 錠は解放し、残った記録は次の prepare の排他錠の下で片付ける。
        if let Some(path) = self.cleanup.cover.take() {
            let _cleanup = std::fs::remove_file(path);
        }
    }
}

impl SandboxChild {
    /// 目的のプログラムの標準入力への書き口を一度だけ取得する。
    pub fn take_stdin(&mut self) -> Option<PipeWriter> {
        self.stdin.take()
    }

    /// 名前空間の中の目的のプログラムのグループへ停止の合図を渡す。
    pub fn stop(&mut self, signal: StopSignal) -> Result<(), SandboxError> {
        self.send_control(match signal {
            StopSignal::Interrupt => b'I',
            StopSignal::Terminate => b'T',
        })
    }

    /// 補助を直ちに終え、名前空間全体を止める。
    pub fn terminate(&mut self) -> Result<(), SandboxError> {
        self.send_control(b'K')
    }

    fn send_control(&mut self, byte: u8) -> Result<(), SandboxError> {
        match self.control.write_all(&[byte]) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
            Err(error) => Err(SandboxError::Io(error)),
        }
    }

    /// 標準入出力の取得、終了要求、プロセス番号の参照に使う。
    /// 終了待ちはこの型の `wait` または `wait_with_output` で行うこと。
    pub fn child_mut(&mut self) -> &mut Child {
        &mut self.child
    }

    /// 回収を確認した実行の部分からだけ呼ぶ。
    pub(crate) fn finish_cleanup(&mut self) -> Result<(), SandboxError> {
        self.cleanup.finish()
    }

    /// 終了を確認してから後始末する。待機に失敗した場合は後始末しない。
    pub fn wait(&mut self) -> Result<ExitStatus, SandboxError> {
        drop(self.stdin.take());
        let status = self.child.wait().map_err(SandboxError::Io)?;
        drop(self.proxy.take());
        self.cleanup.finish()?;
        Ok(status)
    }

    /// 出力の回収と終了の確認を終えてから後始末する。
    pub fn wait_with_output(mut self) -> Result<Output, SandboxError> {
        drop(self.stdin.take());
        let output = self.child.wait_with_output().map_err(SandboxError::Io)?;
        drop(self.proxy.take());
        self.cleanup.finish()?;
        Ok(output)
    }
}

/// 中継の待ち受けを受け取れなかったときの誤り。補助が標準エラー出力に残した失敗の文を
/// そのまま使い、道具の誤りの文に句点を足す呼び出し側と重ならないよう末尾の `.` を除く。
/// 出力が空のときは、受け取りの誤りをそのまま返す（設計書 03-02「Network relay」）。
fn listener_failure(error: io::Error, stderr: &[u8]) -> io::Error {
    let stderr = String::from_utf8_lossy(stderr);
    let detail = stderr
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.trim_end_matches('.'))
        .filter(|line| !line.is_empty())
        .map(|line| line.chars().take(LISTENER_DETAIL_CHARS).collect::<String>());
    if let Some(detail) = detail {
        return io::Error::other(detail);
    }
    match error.to_string().strip_suffix('.') {
        Some(message) => io::Error::other(message.to_owned()),
        None => error,
    }
}

/// 補助の失敗の文として道具の結果に残す長さ。補助は一行にまとめて書くが、
/// bubblewrap の出力を含む場合に備えて切り詰める。
const LISTENER_DETAIL_CHARS: usize = 512;

/// 補助が名前空間の中で作った待ち受けを受け取る。補助が設定を終えるまで待つ。
fn receive_listener(control: &UnixStream) -> io::Result<std::net::TcpListener> {
    use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags, recvmsg};
    control.set_read_timeout(Some(std::time::Duration::from_secs(30)))?;
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut ancillary = RecvAncillaryBuffer::new(&mut space);
    let mut byte = [0_u8];
    let message = loop {
        match recvmsg(
            control,
            &mut [io::IoSliceMut::new(&mut byte)],
            &mut ancillary,
            RecvFlags::CMSG_CLOEXEC,
        ) {
            Err(rustix::io::Errno::INTR) => continue,
            result => break result,
        }
    };
    control.set_read_timeout(None)?;
    let message = message?;
    let mut received = Vec::new();
    for message in ancillary.drain() {
        if let RecvAncillaryMessage::ScmRights(fds) = message {
            received.extend(fds);
        }
    }
    let fd = received.pop();
    match (message.bytes, byte, fd, received.is_empty()) {
        (1, [b'L'], Some(fd), true) if !message.flags.contains(ReturnFlags::CTRUNC) => {
            Ok(std::net::TcpListener::from(fd))
        }
        _ => Err(io::Error::other(text::CONTROL)),
    }
}

fn send_stdin(socket: &UnixStream, fd: &OwnedFd) -> io::Result<()> {
    use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut ancillary = SendAncillaryBuffer::new(&mut space);
    let descriptors = [fd.as_fd()];
    if !ancillary.push(SendAncillaryMessage::ScmRights(&descriptors)) {
        return Err(io::Error::other(text::CONTROL));
    }
    sendmsg(
        socket,
        &[IoSlice::new(b"S")],
        &mut ancillary,
        SendFlags::NOSIGNAL,
    )?;
    Ok(())
}
