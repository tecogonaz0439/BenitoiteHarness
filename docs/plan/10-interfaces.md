# 作業の間の約束

本章は、作業の間で共有するもの（ファイルの配置、モジュールの持ち主、依存のクレートの版、作業をまたいで使う型）を定める。作業は一つずつ順に行うので、後の作業は、前の作業が作った型をソースで読んで使う。本章は、その型の名前と責任を先に決め、別々の作業が似た名前の別の型を作ることを防ぐ。

## ファイルの配置

```text
Cargo.toml                    ワークスペース（[workspace.lints]、[profile.release]）
Cargo.lock
.cargo/config.toml            warnings = "deny"、Linux 向けのリンカと実行の仕方
deny.toml                     依存のライセンスと勧告の検査の設定（勧告は cargo-deny の既定）
scripts/check.sh              完了の前に通す検査
scripts/container-run.sh      Linux 向けのテストの実行ファイルを container の中で走らせる
scripts/remote-linux-run.sh   x86_64 の Linux 向けのテストの実行ファイルを、ssh で届く機械の podman で走らせる
scripts/cloud-linux-setup.sh  使い捨てのクラウドの x86_64 の Linux に、bubblewrap、処理系、Alpine の rootfs、試験の利用者を用意する（P5-42）
scripts/cloud-linux-run.sh    上の rootfs へ移り、root でない利用者でテストを走らせる cargo の runner（P5-42）
crates/benitoiteh/            試作のクレート（ライブラリと実行ファイル）
  src/main.rs                 cli::main を呼ぶだけ
  src/lib.rs                  モジュールの宣言
  src/<モジュール>/mod.rs、text.rs ほか
  prompts/                    LLM に見せる英文（P1 から）
  examples/                   評価・測定・テスト資料の更新の道具（製品の実行ファイルと配布物には含めない）
  tests/                      統合テスト。OS のサンドボックスを要するものは tests/sandbox_*.rs
  tests/support/              統合テストが共有する補助（一時ディレクトリ、模擬の提供者など）
crates/sandbox-probe/         サンドボックスのテストが起動する、決まった操作だけをする小さなプログラム（P0-04）
tools/skill-eval/             評価の実行器、課題、結果の要約（LLM を呼ぶ走行は設計者の了承を要する）
assets/benitoite/v0.0.15/      処理系の Skill の写し（手で直さない。埋め込まず、Skill は起動した処理系から得る。テストが比べる元）
```

`crates/sandbox-probe` は配らない（`publish = false`）。設計書 06-01 の「ワークスペースとクレート」は試作のクレートを一つとするが、これはテストの道具であり、試作の実行ファイルには入らない。`cargo test` はほかのパッケージの実行ファイルを作らないので、`scripts/check.sh` がテストの前に `cargo build -p sandbox-probe` を、ホストと Linux の二つの対象で走らせる。テストの対象の外の操作（ファイルを読む、書く、ソケットにつなぐ、プログラムを起動する）を、引数で指示したとおりに一つ行い、結果を決まった終了状態で返す。例外として `package` の操作だけは、作業ディレクトリの `.probe-steps` を読み、複数の手順を順に行う。

`crates/benitoiteh/examples/` には、判定の実行器 `skill_eval_judge.rs`、大きさを測る `size_probe.rs`、テスト資料を更新する `update_context_expected.rs`、書いた後の検査を測る `bench_write_check.rs` を置く。いずれも製品の実行ファイルと配布物には含めない。

## モジュールの持ち主

[クレートの構成](../ja/design/06-impl/06-01-crate-structure.md)の「モジュール」の表のうち、次の二つは、実装プランで加えたものである。

| モジュール | 役割 | 作る作業 |
|---|---|---|
| `safe_fs` | 範囲の根のディレクトリの記述子から相対に、範囲の外へ出ない形でファイルを開き、読み、書き、名前を付け替え、消す（[道具](../ja/design/01-agent/01-03-tools.md)の「道具の定義の共通の規則」） | P0-02 |
| `http` | HTTP と TLS の設定、ストリーミングの応答の読み取り、打ち切り、データが届かない時間の見張り、名前の解決の差し替え（[提供者の層](../ja/design/02-providers/02-01-provider-layer.md)の「HTTP の通信」） | P0-03 |

`safe_fs` と `http` は、依存の向きで `config` と同じ最下層に置き、ほかのモジュールに依存しない。`provider`（P1）と `tools` の `web_fetch`（P4）が `http` を使い、`tools`・`session`・`config`（書ける場所の検査、P1-04）が `safe_fs` を使う。

P0 で作るモジュールは `cli`（`--version`・`--help`・`__sandbox` の入口だけ）、`safe_fs`、`http`、`sandbox` である。ほかのモジュールは P1 で作る。

## 依存のクレート

版は `=` で固定する。Benitoite の処理系（`v0.0.15`）と同じクレートは同じ版にする。P5-39 では勧告を解消するため処理系のリリースより先に `rustls` を更新したが、`v0.0.15` では処理系も同じ版である。既定の機能を切り、作業が要る機能だけを足す（[クレートの構成](../ja/design/06-impl/06-01-crate-structure.md)の「依存の基準」）。

| クレート | 版 | 使う作業 | 備考 |
|---|---|---|---|
| `ureq` | `=3.4.2` | P0-03 | 機能 `rustls-no-provider`・`platform-verifier`。Benitoite と同じ |
| `rustls` | `=0.23.46` | P0-03 | 版と機能 `std`・`tls12` は Benitoite v0.0.15 と同じ（P5-39 で勧告に合わせて更新） |
| `rustls-graviola` | `=0.4.0` | P0-03 | Benitoite と同じ |
| `graviola` | `=0.4.1` | P5-21 | `default-features = false`。ID トークンの RS256 の検証（設計書 02-01「Sign in with ChatGPT」）。`rustls-graviola` が既に引く版 |
| `rustix` | `=1.1.6` | P0-02 ほか | 機能は要るものだけ（`fs`・`process`・`thread` など）。RUSTSEC-2026-0486（`xattr` 関数の unsound。本リポジトリでは未使用）への対応で 1.1.5 から 1.1.6 へ更新（2026-11-21）。機能 `event`（P5-27）は、ログインの戻り先の待ち受けと接続を `poll` でまとめて待つために使う（設計書 02-01「ログイン」）。`event` の追加前・追加だけを行った後・P5-27 の実装後の release の実行ファイル（macOS aarch64）は、いずれも 5,689,936 バイト（差 0）。新しいクレートは加わらない |
| `serde` | `=1.0.229` | P0-04 ほか | 機能 `std`・`derive` |
| `serde_json` | `=1.0.151` | P0-04 ほか | Benitoite と同じ |
| `getrandom` | `=0.4.3` | P1 | Benitoite と同じ |
| `sha2` | `=0.11.0` | P1 | Benitoite と同じ。機能 `zeroize`（P5-26）。SHA-256 の途中の状態を手放すときに上書きする（設計書 03-04「秘密の扱い」）。release の実行ファイル（macOS aarch64）は 5,689,920 から 5,689,936 バイト（+16）。新しいクレートは加わらない |
| `regex` | `=1.13.1` | P1 | Benitoite と同じ |
| `signal-hook` | `=0.4.5` | P1 | Benitoite と同じ |
| `toml` | `=1.1.8` | P1 | 既定の機能を切り、`std`・`parse`・`serde` を有効にする |
| `ignore` | `=0.4.33` | P1 | |
| `globset` | `=0.4.20` | P1 | `ignore` が依存する版。`ignore` は `globset` を再公開しないので直接加える |
| `similar` | `=3.2.0` | P1 | 機能 `text` |
| `landlock` | `=0.4.7` | P0-05 | Linux だけ（`[target.'cfg(target_os = "linux")'.dependencies]`） |
| `seccompiler` | `=0.5.0` | P0-05 | Linux だけ |
| `libc` | `=0.2.190` | P0-05 | Linux だけ。seccomp の規則の呼び出しの番号と `AF_*`・`SOCK_*` の定数を得るためだけに使い、`unsafe` の関数を呼ばない。Benitoite の `v0.0.15` の `Cargo.lock` と同じ版 |
| `crossterm` | `=0.29.0` | P0-06（`[dev-dependencies]`）、P4 | |
| `unicode-width` | `=0.2.2` | P0-06（`[dev-dependencies]`）、P4 | |
| `zeroize` | `=1.9.1` | P5-20 | `default-features = false`、機能 `alloc`。秘密の入力を補助に渡したら消す（設計書 03-04「段 2」）。`rustls` が既に引く版 |
| `image` | `=0.25.10` | P5-14 | `default-features = false`、機能 `png`・`jpeg`。上限を超える PNG と JPEG を縮める（設計書 01-03「画像のファイルの読み取り」） |

`rustls-platform-verifier` などを直接使う必要が生じたときは、`ureq` が依存する版（`Cargo.lock` の版）に揃える。これは表にないクレートとして止まらなくてよい。`crossterm`・`unicode-width` は、P0-06 では大きさの測定のためだけに `[dev-dependencies]` に置き、P4 で `[dependencies]` に移す。

## 作業をまたいで使う型

P0 の作業が名前と責任を決め、シグネチャの細部を完了の報告に書く。オーケストレータが、取り込むときに本節を実際のシグネチャに合わせて更新する。

### `safe_fs`（P0-02）

P0-02 で作った主な公開の関数は次のとおりである（誤りはすべて `SafeFsError`）。`ScopeRelPath::new`、`ScopeRoot::open`・`real_path`・`open_dir`・`resolve_path(project, requested)`・`open_read`・`metadata`（`std::fs::Metadata`。リンクを辿らない）・`read_dir`（`DirectoryEntry { name, kind }`）・`write(path, contents, create_parents)`・`write_from`・`create_dir`・`remove_file`・`remove_dir`・`symlink`・`read_link`、開いたファイルの実のパスを得る `resolved_path(&File)`。


- `ScopeRoot`: 範囲の根のディレクトリを開いて保持した記述子と、その実のパス。範囲の中の操作はすべてこの型の関数で行う。
- 開いた記述子から実のパスを得る関数（macOS は `rustix::fs::getpath`、Linux は `/proc/self/fd/<n>` の読み取り）。範囲の中のシンボリックリンクを辿って開いたときに、拡張子と守る場所の判定を、開いたものの実のパスで行うため。
- `ScopeRelPath`: 根からの相対のパス。空の要素、`.`、`..`、絶対のパスを持たないことを、作るときに確かめた値。
- 操作: 読むために開く、メタデータ（リンクを辿らない）、ディレクトリの一覧、同じディレクトリの一時ファイルに書いてから名前を付け替える書き込み、新しいディレクトリの作成、ファイルとシンボリックリンクの削除、シンボリックリンクの作成と読み取り。
- 誤り: `SafeFsError`。範囲の外へ出るパス、途中の要素のシンボリックリンク（macOS で辿れないとき）、OS の誤りを分ける。

### `http`（P0-03）

P0-03 で作った主な公開の関数は次のとおりである（`Uri`・`HeaderMap`・`HeaderValue` は `http` から再公開）。`HttpClient::new(HttpTimeouts)`、`get(uri, headers, limit) -> HttpResponse`、`get_resolved(uri, headers, addresses, limit)`、`post_json(uri, headers, json) -> HttpStream`。`HttpStream` は `poll(wait) -> StreamEvent`（`Headers`・`Data`・`Finished`・`Pending`）、`cancellation()`、`last_received()`、`check_timeouts()`、`join()` を持つ。データが届かない時間の見張りは、呼び出す側が `poll` か `check_timeouts` で行う。HTTP の状態の誤りは、状態、`Retry-After`、応答のヘッダ、本文の先頭 64 KiB を保つ。


- `HttpClient`: 接続を使い回す HTTP のクライアント。TLS の設定（`rustls` と `rustls-graviola`、OS の証明書の検証）を持つ。
- ストリーミングの要求は、応答の本文を別のスレッドで読み、受け取ったバイト列を長さに上限のあるチャネルで渡す。打ち切りの印（取り消し）と、最後にデータを受け取った時刻を、呼び出した側が見られるようにする。
- 時間の上限: 接続 10 秒、ヘッダまで 120 秒、データが届かない時間 300 秒、全体 30 分。値は呼び出す側が変えられる（テストで短くするため）。
- 名前の解決の差し替え: 判定済みのアドレスだけに接続する形（`web_fetch` のため）。

### `sandbox`（P0-04、P0-05、P0-07）

- P5-34（2026-10-21、オーケストレータの決定）で `PolicyConfig.allow_loopback_port: Option<std::num::NonZeroU16>` を加える。省略時は `None`。製品の経路は設定しない。macOS の評価の実行器の引数だけが localhost の指定ポートへの外向きの IP 接続を許し、Linux は指定を拒む。`allow_ip` の既定値と意味は変えない。

P0-04 で作った型: 方針の入力 `PolicyConfig`（`readable: ReadAccess`（`All`・`Roots`）、`denied_read`、`writable`、`protected_names`、`allow_ip`、`network_proxy`（中継の方式で IP のソケットを許し、外向きは中継の口だけにする）、`programs: ProgramAccess`（`Unrestricted`・`Only`）、`deny_exec_in_writable`（既定は真））と、検証済みの `SandboxPolicy::new(config)`。`SandboxPolicy::seatbelt_profile()`、`SandboxCommand::to_command(&self, helper: &Path) -> Result<Command, SandboxError>`。


- `SandboxPolicy`: 方針の要素（[OS のサンドボックス](../ja/design/03-safety/03-02-sandbox.md)の「方針の要素」）を持つ値。読める範囲、読ませない場所、書ける場所、書ける場所の中の守る名前、IP の通信の可否、起動できるプログラム（制限しない／列挙した実のパスだけ）、書ける場所のファイルの実行の拒否。JSON にでき、`__sandbox` の引数として渡せる。パスはすべて実の絶対のパスとする。
- `SandboxCommand`: 方針、プログラム、引数、作業ディレクトリ、環境変数、標準入力の扱い。OS ごとの起動の形（macOS の `sandbox-exec`、Linux の `__sandbox`）に変えて `std::process::Command` を作る。補助のプロセス（`benitoiteh` の実行ファイル）のパスを引数に取る。macOS の `to_command(&self, helper: &Path)` も `__session` を使う。P0-04 の時点の Linux では、掛けられないという誤りを返していた。
- P5-31 で、macOS の `SandboxCommand::to_command_with_limits(&self, helper: &Path, limits: session::ResourceLimits) -> Result<Command, SandboxError>` を加えた。`to_command` は上限を変えない既存の口として残す。`session::ResourceLimits { cpu_seconds: Option<u64>, file_size_bytes: Option<u64> }` の `None` は変更なし、`Some` は正の上限である。`session::command_with_limits(helper: &Path, program: &Path, limits: ResourceLimits) -> Command` は、`__session` の `--rlimit-cpu` と `--rlimit-fsize` を組み立てる。補助は setsid の後、exec の前に上限を掛け、すでに継いだ小さいソフト・ハードの上限は広げない。呼び出し元の上限は変えない。
- P0-07 で、Linux の起動の形を次のとおりにした（Linux だけに公開する。macOS の `to_command` は変えていない。Linux の `to_command` は除いた）。
  - `SandboxCommand::prepare(&self, helper: &Path, scratch: &Path, placeholders: &Path) -> Result<PreparedSandbox, SandboxError>`（P2-03 で `placeholders` を加えた。呼び出す側は `data_dir.join("placeholders")` を渡す。書ける場所の外の、権限 700 のディレクトリでなければ `InvalidPolicy`）。`/usr/bin/bwrap` の引数を作る。`scratch` は、読ませない場所のファイルを覆う権限 000 の空のファイルを置く、書ける場所の外のディレクトリである。補助のプロセスの実行ファイルが書ける場所の中にあれば `InvalidPolicy` を返す。
  - `PreparedSandbox`: `get_program`・`get_args`（別のプログラムで包むため）、`spawn`・`spawn_wrapped(wrapper: Command)`・`output`・`output_wrapped`。
  - `SandboxChild`: `child_mut`、`wait`、`wait_with_output`。塞ぐために作らせた空のディレクトリと覆いのファイルは、子の終了を確かめた後にだけ片付ける。`Drop` では片付けない。
  - `probe_linux(helper: &Path, scratch: &Path) -> Result<LinuxAvailability, SandboxError>`。`LinuxAvailability` は `bubblewrap`・`user_namespaces`・`landlock_v3`・`seccomp` の欄を持ち、値は `CapabilityStatus`（`Available`・`Unavailable(String)`・`NotChecked`）である。
  - 方針の検査は、`protected_names` に綴りどおりの `.git` と `.benitoiteh` を含むことを求める。
  - P2-04 で、`check_bubblewrap() -> CapabilityStatus`（setuid の印がなく、版が 0.8.0 以上か。プロセスの中で一度だけ求める）を加えた。`probe_linux` と `prepare` の両方が使い、`prepare` は使えなければ `SandboxError::Unavailable` を返す。
- `SandboxPolicy` の中のパスは正規の形（`std::fs::canonicalize` の結果。macOS の `/var` は `/private/var`）とし、作るときに確かめる。理由: Seatbelt は正規の形のパスで照合するので、`/var/folders` の形では規則が当たらない。
- `SandboxError`: 方針の誤り、掛けられない、補助のプロセスの段階ごとの失敗。
- P2-01 で、子プロセスの実行の部分 `benitoiteh::sandbox::run` を加えた。道具が子プロセスを動かすときは、この部分を通す。
  - `run(command: impl Into<RunCommand>, input: Vec<u8>, stdout: Arc<Mutex<O>>, stderr: Arc<Mutex<E>>, limits: RunLimits, cancelled: &AtomicBool) -> Result<RunOutcome, RunError>`（`O`・`E` は `Write + Send + 'static`）。`RunCommand` は `Command`（macOS の `sandbox-exec` で包んだもの、またはサンドボックスなし）か、Linux の `PreparedSandbox`。
  - `RunLimits { timeout, stop_signal: StopSignal（Interrupt・Terminate）, grace（既定 10 秒）, pipe_close_wait（既定 2 秒） }`、`RunOutcome { status, end: RunEnd（Exited・TimedOut・Cancelled）, leftovers: Leftovers（None・PossiblyRemaining） }`、`RunError`（`Io`・`Sandbox`）。
  - `run` に `PreparedSandbox` を渡すときは、入力があれば `SandboxStdin::Piped`、なければ `Null` で準備する。Linux の bubblewrap の標準入力は、補助のプロセスへの制御のソケットである。
  - Linux の `SandboxChild` に `take_stdin`・`stop(StopSignal)`・`terminate` を加えた。補助のプロセスは bubblewrap の名前空間の pid 1 として動く（`--as-pid-1`）。

- `sandbox::proxy::{NetworkGate, ProxyRun, Relay, RelayError, set_proxy_environment, LINUX_PORT}`（`sandbox/proxy.rs`、`sandbox/proxy/relay.rs`、`sandbox/proxy/http.rs`）。`NetworkGate::new(allowed, ask)` は通常モードの門、`NetworkGate::restricted(allowed, ask, loopback_port: Option<u16>)` は制限モードの門であり、`loopback_port()` と `is_restricted()` を持つ。`ProxyRun::new`・`with_token`・`with_named`・`with_token_and_named` が一回の実行の中継の状態を作り、`finish()` で終了を確定する。`Relay::start(gate: &Arc<NetworkGate>, command: String, cwd: PathBuf, named: Vec<Scope>, policy: SandboxPolicy) -> Result<(SandboxPolicy, Relay, String), RelayError>` は OS ごとの待ち受けと子に渡す方針、プロキシの URL を返す。`Relay` は `run: Arc<ProxyRun>` を持ち、落とすと `finish()` を呼ぶ。`RelayError` は `Listener`・`Random`・`Serve`・`Policy` の四つ。`set_proxy_environment(env, url)` は六つのプロキシの変数を入れ、`NO_PROXY`・`no_proxy` を除く。`tools::benitoite_process::prepare(run, effects, command, arguments: impl FnOnce(Option<&str>) -> Vec<OsString>, settings: RunSettings) -> Result<(RunCommand, Option<Relay>), SandboxError>` は、中継の方式なら `Relay::start` を呼び、URL を引数の組み立てに渡す。`RunSettings { named: Vec<Scope>, piped: bool, automatic: bool, write_agents: bool }`。

### 通常モードの起動の準備（P3-02）

- `sandbox::normal_policy(sandbox: Sandbox, locations: &WritableLocations, network: bool, denied_candidates: &[PathBuf]) -> Result<Option<SandboxPolicy>, SandboxError>`。`danger-full-access` は `None`。ない読ませない場所の候補は入れない。
- `sandbox::check_availability(helper: &Path, scratch: &Path) -> Result<(), SandboxError>`。macOS は `/usr/bin/sandbox-exec` の有無、Linux は `probe_linux` の四つの欄。
- `config::PROVIDER_KEY_ENV_VARS` と `config::child_environment(inherited, referenced_keys, rules: &EnvironmentRules, temporary, sandbox: Option<(&str, bool)>) -> BTreeMap<OsString, OsString>`。子プロセスの環境は、どの起動の形でもこの関数で作る。`rules` は `UserConfig::environment.rules()`（書かなければ `allow *` の一行。P5-49）で、規則を当てた後に提供者のキー（`referenced_keys` を含む）を除き、`benitoiteh` の変数を設定する。`config::ineffective_rules` は、除いても結果が変わらない行の位置を返す（doctor が使う）。
- `config::writable::validate_writable_with_executable(...)`。書ける場所が `benitoiteh` の実行ファイルを含めば `WritableRule::Executable` で拒む。
- `tools::ShellContext`（子プロセスの方針と名前、補助のプロセスのパス、Linux の一時の場所と `placeholders`、子プロセスの環境、承認の方針）。`ToolContext` に足して道具へ渡す。

### 承認の方針（P3-04）

- `approval::ApprovalKind::{WriteScope, Command, Escalate}`、`ApprovalFacts { command, cwd, path, sandbox_policy }`（どれも `Option`）、`ApprovalPolicy { approval: Approval, sandbox: Sandbox, sandboxed: bool }`、`Decision::{Allow, Ask, Deny}`。
- `approval::decide(policy: &ApprovalPolicy, kind: ApprovalKind, facts: &ApprovalFacts, allowed: &BTreeSet<String>) -> Decision`。03-03 の表のとおり。
- `Approver::approve(&mut self, request: &ApprovalRecord) -> ApprovalAnswer`。`ApprovalAnswer { outcome: ApprovalOutcome, message: Option<String> }`。`ApprovalOutcome` は `Approved`・`ApprovedForSession`・`Denied`・`DeniedWithMessage`・`Cancelled`。
- `Agent::with_approvals(self, Box<dyn Approver>, ApprovalPolicy) -> Self`。このセッションで許したコマンドの集合は `Agent` が持つ。
- `tools::ApprovalRequest { kind, facts, justification, summary }` を `ToolOutput::needs_approval(request)` で返すと、ループが判定して、許せば `ApprovalStatus::Approved` で実行し直す。確認しうる道具は `parallel: false` にする。
- `ShellContext` に `writable_roots`（選んだ方針の書ける場所の実のパス）、`sandbox`、`sandboxed` を加えた。
- 方針による拒否は `approval::policy_denial_message(kind)`、利用者による拒否は `approval::user_denial_message(kind, message)`。集計の `approvals.policy_denied`。

### 道具 `bash`（P3-05）

- `tools::Invocation<'a> { call_id: &'a str, cancelled: &'a AtomicBool }`。`ToolSet::execute_validated(&self, context, call, approval, invocation: Invocation<'_>) -> ToolOutput`。`ToolSet::execute` は立たない印と `direct-<n>` の ID を渡す。
- `ToolContext::with_session(self, Session) -> Self`。道具が `spill/` に書くときに使う。
- `ToolOutput.spill: Option<SpillInfo>`（`SpillInfo` は `Eq`）。ループが `Record::ToolResult` の `spill` に入れる。`SpillWriter::discard(self)` は書き手を閉じてファイルを消す。
- `Agent` は、`ShellContext` があれば、判定に使う `sandbox` と `sandboxed`（`ShellContext.policy` が `Some` か）を `ShellContext` から取る。
- 道具の一覧は `definitions(mode)` で作り、`text::unknown_tool` はその名前を並べる。

### 圧縮（P4-01）

- `Agent::compact(instructions, cancelled, events) -> Result<CompactReport, AgentError>` と `Agent::compact_with_options(CompactOptions { reason, instructions, keep_recent }, ...)`。`CompactReport { outcome: CompactOutcome::{Compacted, NothingToCompact, Cancelled, Failed}, usage, estimate_before, estimate_after, summarized_items, kept_items, kept_estimate }`。
- `session::CompactionReason::{Threshold, Manual, Overflow}`（`agent` からも再公開）。`Record::Compaction { conversation, reason, summarized_items, kept_items, usage, kept_estimate }`、`AgentEvent::Compaction { reason, summarized_items, kept_items, estimate_before, estimate_after, usage, kept_estimate }`、`Summary.compactions`、`Summary::add_usage`。
- `UserPartKind::Summary`、`AgentError::Compaction`（`kind` は `compaction`）。
- `session::FileHistory { read, modified }`（`add_call`、`from_records`）。
- 推論を除く処理は `agent/compaction/conversation.rs` にある（P4-02 で共有の関数に切り出す）。

### 完了の前の確かめ（P5-29）

- `config::AgentBehaviorConfig { completion_check: bool }`。既定は `false`。`UserConfig.agent`・`ResolvedExec.agent`・`AgentConfig.agent` で渡す。利用者の設定だけで受け付け、プロジェクトの設定の `[agent]` は拒む。
- `Header.completion_check: Option<bool>`。最初の起動で有効なときだけ `Some(true)` を書く。再開・フォークでヘッダの設定を更新しない。段ごとの実効値は P5-30 の `SessionStart` に記録する。
- 促しの文は `crates/benitoiteh/prompts/completion-check.md` に置き、実行ファイルに埋め込む。`<completion_check>` で囲み、環境の情報として会話の末尾に一度だけ加える。条件は[エージェントのループ](../ja/design/01-agent/01-01-agent-loop.md)の「完了の前の確かめ」に従う。

### 圧縮の評価の設定と記録（P5-30）

- `config::CompactionConfig { reserve_tokens: u64, keep_tokens: u64 }`。既定は 16,384 と 20,000。`UserConfig.compaction`・`ResolvedExec.compaction`・`AgentConfig.compaction` で渡す。利用者の設定だけで変更でき、`ProjectConfig` はこの欄を持たない。設定の未知の欄は拒む。再開では現在の利用者の設定を使う。
- `session::RecordedCompaction { reserve_tokens: u64, keep_tokens: u64 }`。`From<CompactionConfig>` で実効値を写す。記録の未知の欄は無視し、設定の型の検査とは分ける。
- `Header.compaction: Option<RecordedCompaction>`。最初の起動の値が既定と異なるときだけ書く。再開・フォークでヘッダの設定を更新しない。
- `Record::SessionStart`・`AgentEvent::SessionStart` の `compaction: Option<RecordedCompaction>` と `completion_check: Option<bool>`。その段の実効値を、新しい記録とイベントには既定値でも `Some` で書く。再開・フォークからの起動も同じである。旧記録の欠落は `None` として読める。
- `CompactReport.kept_estimate: u64`。残すと選んだ範囲の、再構築前の `item_bytes` の和を 3 で切り上げて割った値。`SameDestination` で推論を除く場合は、送る範囲の見積もりより多くなりうる。残す範囲がなければ 0。
- `Record::Compaction`・`AgentEvent::Compaction` の `usage: Option<Usage>` と `kept_estimate: Option<u64>`。新しい圧縮では `Some` で書き、旧記録の欠落は `None` として読める。`usage` はその圧縮の要約の要求とやり直しの和であり、通常の集計へ加算済みなので再加算しない。前後の見積もり `estimate_before`・`estimate_after` はイベントだけに持つ。記録はイベントより先に追記し、`AgentEvent::Compaction` から記録を重ねて作らない。

### 再開とセッションの一覧（P4-02）

- `Session::open(paths, id)`（錠を取り、失敗してもディレクトリに触れない）。残った一時ディレクトリを消せなかったときの知らせは `Session::startup_notices(&self) -> &[String]` で返す（P5-25）。`CleanupReport.temporary_unsafe_removed` と `CleanupReport::diagnostics()`（P5-25）。切れた最後の行は最初の追記の直前に切り詰める。`session::ResumeState`（会話、補う結果、番の番号の最大、最後のモード・提供者・モデル・プロジェクト、推論の区間、`FileHistory`）。
- `Agent::resume(...)`。`Record::SessionStart`・`AgentEvent::SessionStart` に `resumed`・`base_url`・ハッシュの欄。
- 推論を除く共有の関数は `agent/reasoning.rs`。`CompactOptions` に `separate_request`、`CompactionReason::Resume`。
- 書ける量: `Session::reserve(bytes) -> bool`・`release(bytes)`（`spill/` と `objects/` で共有）。`session::storage_usage`。
- `benitoiteh sessions [--project <dir>] [--json]`。期間は記録の更新の時刻で判定する。

### 巻き戻し（P4-03）

- `safe_fs` のリンクを一切辿らない口（Linux は `openat2` の `RESOLVE_NO_SYMLINKS|BENEATH`、macOS は `O_NOFOLLOW_ANY`（`0x20000000`。`O_NOFOLLOW` と同時に使わない））。起動のときの自己の確かめ。
- `rewind` のモジュール: 時点の記録（`CheckpointLimits`、`CheckpointStats`）と戻す処理。`Record::Checkpoint(Checkpoint { id, reason: CheckpointReason, turn, call_id, created_at, items, generation, manifest, incomplete })`、`Record::WriteTarget { call_id, real_path }`。
- `Agent::checkpoints()`、`set_checkpoint_limits`、`checkpoint_stats`、`rewind(checkpoint, scope: RewindScope, allow_incomplete, events) -> RewindReport { restored, removed, created, failures, irreversible, before_rewind, conversation_rewound, changed_paths }`。
- 中身と一覧は `objects/` に SHA-256 を名前として置き、書ける量に数える。一覧は中身だけで、変わらなければ重ねて保存しない。

### `web_fetch`（P4-04）

- `ApprovalKind::WebFetch`、`ApprovalFacts { url, domain }`。`decide` はこのセッションで許したドメインの集合を受け取る。`Invocation.session_domains`。
- `ToolContext::with_web_fetch(WebFetchContext { allowed_domains, client })`、`HttpClient::with_timeouts`。`config::domain` の正規化。
- 戻せないものの一覧に `web_fetch` が入る。

### 安全な辿り方と読み方（P4-09）

- `safe_fs::gitignore`（`.gitignore` を待たない形で 1 MiB まで読み、不正な行を飛ばし BOM を除く）。rewind と `glob`・`grep` が共有する。
- `ToolContext::with_search_limits(SearchLimits { max_entries, max_duration, max_file_bytes })`（既定より広げられない）。`glob`・`grep` に取り消しの印を渡す。
- `grep`・`read` は 64 MiB を超えるファイルを飛ばすか拒む。

### `doctor`（P4-05）

- `benitoiteh doctor [--project <dir>] [--json]`。`cli::doctor`。`LinuxAvailability.capabilities`、bubblewrap の版を返す公開の関数、`session::quota::TOTAL_LIMIT`、読ませない場所の候補の共有の関数。

### 対話の画面の土台（P4-06）

- `cli::exec::prepare(args, paths, check_sandbox) -> Result<Prepared, PreparationError>`。`Prepared { agent, session, status: ui::tui::Status, diagnostics, panic_record }`、`PreparationError { error, diagnostics }`。依頼の読み取りは `exec::run` に移した。
- `ui::tui`: 画面の芯（端末の大きさ、入力のイベント、`AgentEvent`、書き先を外から受け取る）、`SafeText`、`control` のモジュール（許す制御の列だけを作る）、`TerminalOutput`（復元の後は書かない）、`TerminalRestore`、`InputSource { poll, termination_count }`、`Worker`（`Agent` を別のスレッドで動かす）。一枚を一回の `write` と `flush` で書く。
- `Agent::context_estimate()`、`context_window()`。`AgentEvent::ToolResult` の `screen`・`display`（`exec --json` には `display` を出さない）、`ToolOutput::screen`。
- `cli::panic::install` は端末を戻すかを指定できる。終える印と依頼ごとの取り消しの印を分けた。上限の通知はイベントで返す。

### 対話の操作と確認の画面（P4-07）

- `agent`: `RunControl { cancel_step, cancel_run, steering: Receiver<String> }`、`RunReport { outcome, summary, remaining_steering }`、`Agent::run_controlled(request, control, events) -> Result<RunReport, AgentError>`（従来の `run` は包む関数として残す）。
- `approval`: `ApprovalPrompt { request: ApprovalRecord, reply: SyncSender<ApprovalAnswer> }`、`InteractiveApprover::channel() -> (Self, Receiver<ApprovalPrompt>)`。取り消すときは、実行側が `Worker::cancel()` で二つの印を立ててから `Screen::cancel_confirmation()` で `Cancelled` を送る。
- `cli::exec::prepare(args, paths, check_sandbox, confirm_mode_change: &mut dyn FnMut(&ModeChange) -> bool)`。`UserConfig::resolve_resume(.., allow_mode_change)`。`DataPaths::history_dir`。
- `ui::tui`: `Screen::input_at(event, read_at, now, running) -> Action`、`InputSource::{poll_timed, discard_pending}`（`discard_pending` は Resize と Ctrl+C を残す）、`confirm(screen, input, output, terminated, cursor_position) -> io::Result<bool>`。確認の画面の並べ方と収まりの判定は `ui::tui::confirmation`、目に見えない文字と幅の見積もりは `ui::tui::unicode`。
- `sandbox`: 道具の子は `benitoiteh __session -- <絶対パスのプログラム> <引数...>` を挟んで新しいセッションで起動する（`sandbox::session`。失敗は終了状態 125）。Linux の bubblewrap の中は `--new-session`。新しく子を起動する道具（P2 の処理系の道具など）は、同じ口を使う。

### `/` で始まるコマンド（P4-08）

- `agent`: `AgentStatus`（`agent/status.rs`）、`Agent::rewind_preview(checkpoint, scope)`、時点の一覧の依頼の先頭と道具の名前・引数、`Agent::end(reason)`。`rewind::RewindError::IncompleteBefore { checkpoint, incomplete }`。
- `ui::tui`: `NewSession { agent, session, status, diagnostics }` を返す関数を画面の芯が受け取る。コマンドの解釈は `ui/tui/commands.rs`、選択の画面は `ui/tui/selection.rs`、`Confirmation` に `/rewind` の確かめの種類。
- `cli::exec::prepare` は `SessionOverrides`（モード、プロジェクト、サンドボックス、承認、`normal.network`、`normal.writable_roots`、`restricted.allowed_programs`）を受け取る。`/new` は今のセッションの解いた値を渡す。新しく安全に関わる設定を使い始める作業（P2-05 の `benitoite.path`、P2-09 の `scratch_auto_effects`）は、ここに加えて固定する。

### 処理系の見つけ方と問い合わせ（P2-05）

- `benitoite`（新、持ち主 P2-05）: `PROMPT_VERIFIED_VERSION = "0.0.15"`、`discover(configured, path, locations) -> Result<PathBuf, BenitoiteError>`、`validate_executable(path, locations, allowed_program) -> Result<(PathBuf, String), BenitoiteError>`（実のパスと SHA-256。`O_NOFOLLOW|O_NONBLOCK` で開いた一つの記述子で形とハッシュを確かめる）、`json_object(bytes, kind) -> Result<Map<String, Value>, BenitoiteError>`（一つの完全なオブジェクト、`schemaVersion` 1、`kind`）。
- `Processor { path, version, build, sha256 }`、`Processor::query(&self, args, QueryLimits { timeout, grace }, cancelled) -> Result<QueryOutput { stdout, stderr }, BenitoiteError>`、`version_warning()`。`pub(crate) Processor::inspect(configured, path, QueryContext)`。`QueryContext { helper, scratch, placeholders, env, locations, denied_candidates, launcher }`、`QueryLauncher { Sandboxed, Unsandboxed, #[cfg(test)] TestDirect }`（`Unsandboxed` は通常モードで実際にサンドボックスを外したときだけ）。
- `BenitoiteError { Io, Invalid(&'static str), Sandbox, Run, Exit { code, stderr }, TimedOut, Cancelled, OutputLimit }`。標準出力は 16 MiB で止め、標準エラー出力は先頭 64 KiB を保つ（P2-07 で検査の上限を足す）。残りうるプロセスは誤りにする。
- `sandbox::restricted_policy(&RestrictedAccess { write_project, network, programs, readable, write_agents, replaceable_file }, locations, denied_candidates)`（`sandbox/restricted.rs`）。`RestrictedNetwork` は `None`・`Relay`・`AllIp` の三つの値であり、`Http.Listen` を含むときは `AllIp`、`Http.Connect` だけのときは `Relay` になる。エフェクトから `RestrictedAccess` を作るのは `benitoite` の側（P2-08）。
- `session`: `RecordedBenitoite` に `sha256`・`build`・`skill_content_hash`（`serde(default)`）。`recorded_benitoite(paths, id)`、`previous_benitoite(paths, project, current)`。`ToolContext::with_benitoite(Option<Arc<Processor>>)`、`Environment::with_startup_notice`・`startup_notice() -> &[String]`、`AgentStatus` の `benitoite_path`・`benitoite_version`。
- テスト: `tests/support/processor.rs` が `BENITOITEH_TEST_BENITOITE` から処理系を得る（なければ理由を示して失敗）。Linux の段は `BENITOITEH_TEST_BENITOITE_AARCH64`・`_X86_64` を同じパスに見せる。制限モードの統合テストは `tests/sandbox_exec_restricted.rs`。

### Skill の文書と参照の道具（P2-06）

- `benitoite::skill`: `SkillDocument::from_json(requested_name, stdout)`（`text()`・`content_hash()`）、`SkillDocuments`（`new(問い合わせの関数)`・`from_processor(Arc<Processor>)`。名前ごとに一度だけ問い合わせ、成功だけを保つ）、属性と注釈の解析、`query_reason`（`BenitoiteError` を Skill 向けの理由にする）。`benitoite::text::skill_exit(code)`。
- `ToolContext` の公開の欄 `benitoite: Option<Arc<Processor>>` と `skill`。`Agent::new` は `tool_context.skill.is_some()` で `ToolSet::new(mode)` か `ToolSet::without_benitoite(mode)` を選ぶ。`SystemContext::new(tools, skill)`。道具の定義の `arg_described(name, kind, required, description)`（definitions.rs の非公開の関数）。
- 道具 `benitoite_reference`（`read.rs` の `LineStyle::Reference` で区切る）と `benitoite_explain`。`tools::text::SKILL_UNAVAILABLE`・`skill_failure`。
- `assets/benitoite/v0.0.6/`・`assets/benitoite/v0.0.12/`・`assets/benitoite/v0.0.14/` は消した。`assets/benitoite/v0.0.15/` はテストが比べる元である。

### 診断と検査（P2-07）

- `benitoite::diagnostics`（新）: 診断の行の読み取り、終了状態による分類、重なりのまとめ（位置のファイルのパスそのもので調べる）、読まないファイルの診断を件数だけにする規則、文の形。添える行は `ToolContext` の `read` と同じ規則で読む（`tools/paths.rs`）。
- `benitoite::CheckQuery`（`dyn Fn(&[OsString], QueryLimits, &AtomicBool) -> Result<QueryOutput, BenitoiteError> + Send + Sync`）、`ToolContext::with_check_query`。`exec` が `Processor::query` を包んで渡す。口がないことを「処理系を持たない」とする。
- `QueryLimits` に `stderr: StderrLimit`（既定は先頭 64 KiB。検査は 16 MiB で止める）、`BenitoiteError::DiagnosticsLimit`。
- `ToolOutput` に `check_launch: Option<CheckLaunch>`・`check: Option<CheckOutcome { key, failed, diagnostics }>`。回数は `agent/execution.rs` の `Agent::result` で数え、`AgentError::CheckFixLimit` で止める。`Summary.checks`・`after_write_checks`・`fixes`。
- 道具 `benitoite_check`（`bash` の後、`benitoite_explain` の前。`without_benitoite` は除く）。書いた後の検査は `write`・`edit` の結果の `text` にだけ加える。

### 実行の前の検査とスクリプトの実行（P2-08）

- `benitoite::effects`: `Effect`（14 の名前。`Log` を含む。`name()`・`from_name()`）、`names(effects, include_assert)`（綴りの順）、`restricted_access(effects, processor, allowed) -> RestrictedAccess`。
- `benitoite::report`: `parse(bytes, status, ReportKind { Run, Test }) -> Result<InspectionReport { effects, bounds, limits, shell_reference, sources }, ReportError { Check(Vec<Diagnostic>), Invalid(String) }>`（`report/decode.rs` で型を付けて直接読む）。`parse_with_entry_form(bytes, status, kind, expected: EntryForm)` は、報告の各 Target の `entryForm` を `EntryForm { SingleFile, Project }` と照合する（欄の無い `null` は渡した形、知らない綴りと文字列でない値は無効）。`ApprovalSource { display_path, content_hash: ContentHash { algorithm, value } }`。
- `benitoite::RunContext { scratch_auto_effects, test_timeout, processor, helper, bubblewrap, scratch, placeholders, env, locations, denied_candidates, allowed_programs, network: Arc<NetworkGate> }`、`ToolContext::with_run_context`（`ToolContext.run`）。`network` は制限モードの中継の門であり、セッションで一つ作る。`BenitoiteError::Exit` に `stdout`。`tools/benitoite_process.rs` の `check_arguments`・`test_check_arguments`（基点を付けない）と `run_arguments`（`effects`、`http_proxy: Option<&str>`、入口、スクリプトの引数、`work`、`tmp`）・`test_arguments`（`effects`、`http_proxy: Option<&str>`、対象の一覧、`work`、`tmp`）（戻り値は `(Vec<OsString>, Vec<Base>)`。`--allow-effects` の後に `--http-proxy` を置き、`--work`・`--tmp` を入口の前に付け、`accepted_base` が受け付けない基点は外して `skipped_base_line` の一行を結果に足す）、`create_run_directory_if_accepted`（受け付ける親のときだけ `create_run_directory` を呼ぶ）・`create_run_directory`（`create_dir_root` で `run-<32 桁>` を作る）・`create_run_directory_with`（名前の作り方を差し替える単体の試験用）。
- `tools`: `ConfirmKey { Run { path: PathBuf, entry_form: EntryForm }, Test(Vec<PathBuf>) }`・`ConfirmKey::from_facts(kind, facts)`（入口の形は事実の `entry_form` から作る）、`Invocation.confirmed_effects`、`ToolOutput` の `processor_launches`・`stderr_spill`・`stop_run`、`tools/process_output.rs`（`bash` と共有する末尾の保ち方）。`ToolId::BenitoiteRun`。
- `approval`: `ApprovalKind::Effects`、`ApprovalFacts` の `targets`・`entry_form: EntryForm`（`serde(default, skip_serializing_if)`。既定は `SingleFile`）・`effects`・`added_effects`・`shell_reference`・`sources`（`serde(default, skip_serializing_if)`）、`effects_summary(facts, project)`、`user_denial_message(kind, facts, project, message)`。`ConfirmedEffects { bounds, limits, entry_form: Option<EntryForm> }` とし、一回限りの集合では `entry_form: Some(...)`、`tools/benitoite_process.rs` の `ScriptRun.entry_form: EntryForm` で実行の直前に確かめる。確認した集合は `Approved` のときだけ広がる。
- `agent`: `AgentError::LeftoverProcesses`、`CheckpointReason::BenitoiteRun`、`Record::ToolResult.stderr_spill`。
- 診断の部品（P2-07）は、長すぎるパス（4096 バイトか 256 要素を超える）と、パスの要素数の判定の予算を超えたものを「読まない」に数え、解決は先頭の 1,000 件までとする。読まないパスの重なりの判定は存在を調べない。

### テストの実行と非対話の `--allow`（P2-12）

- `benitoite::test_results`（`pub(crate)`）: `Results::new(other)`・`end_line()`・`summary(code, completed) -> (String, bool)`・`render(...)`。失敗したテストの出力は全体で 32 KiB、保つ失敗は 1,000 件かつ 16 MiB（保った量で数える）。`benitoite::display`（`pub(crate)`）: `one_line`・`quoted`・`line_with_budget`・`quoted_with_budget`・`source_line`（C0・DEL・C1・U+2028・U+2029・双方向の書式を `\n`・`\u{..}` に逃がし、2,000 文字で切る）。診断の一行の形 `render_one_line` は `benitoite_check`・`benitoite_run` と共有する。
- `benitoite::diagnostics`: `unread_imports(sources, resolver, cancelled) -> usize`（`pub(crate)`。（表示のパス、ハッシュ）の組で数え、解いたファイルの SHA-256 を `contentHash` と照合する）。`DiagnosticSources::content_hash(file, cancelled) -> Option<String>`（既定は `None` で、照合できないものは読まないに数える。`ToolContext` が `read` と同じ開き方で実装する）。
- `benitoite::RunContext.test_timeout`。
- `tools`: `ToolId::BenitoiteTest`、`tools/benitoite_process.rs`（`benitoite_run` と共有する準備・描き方・後始末）、`ToolContext.noninteractive`（`pub(crate)`。`AgentConfig.allow_effects.is_some()` から立てる）、`ConfirmKey::Test(Vec<PathBuf>)`（並べて重ねを除く）。`tools::text`・`tools::process_output` は `pub(crate)`。
- `approval`: `ApprovalKind::TestEffects`、`ApprovalFacts.unread_imports: usize`（0 のときは記録から省く）、`test_effects_summary`・`allow_denied`・`unread_imports_denied`。
- `agent`: `AgentConfig.allow_effects: Option<BTreeSet<Effect>>`、`AgentError::EffectsNotAllowed(String)`（範囲の外で 3 回続けて断ったとき）。`cli`: `ExecArgs.allow`（制限モードだけ）。
- 読まないファイルを取り込む実行は、対話では毎回確認を求め、非対話では断る（`benitoite_run` と `benitoite_test`。`benitoite_scratch` は P2-09 で当てる）。

### 一時的なスクリプト（P2-09）

- `tools`: `ToolId::BenitoiteScratch`（`code`・`args`・`stdin`。並べない。120 秒）。実行の本体は `tools/benitoite_process.rs` に移して `benitoite_run` と共有する。`ToolContext::remember_scratch_automatic(call_id, effects, explicitly_allowed)`（`pub(crate)`。非対話の和のうち `--allow` にない分を、その呼び出しの呼び直しにだけ持たせる）。呼び直しは `call_id` で覚えたファイルを開き直し、新しく書かない。
- `safe_fs::ScopeRoot::create_new(path) -> Result<File, SafeFsError>`（`O_CREAT|O_EXCL|O_NOFOLLOW`、0600）。
- `sandbox::PolicyConfig` に `readable_files: Vec<PathBuf>`（配下を含まない一つのファイル）と `readable_metadata: Vec<PathBuf>`（macOS でメタデータだけを許す）。`sandbox::restricted::scratch_policy(...)`（確認なしの実行の読める範囲）。
- `benitoite::RunContext.scratch_auto_effects: BTreeSet<Effect>`、`benitoite::effects::scratch_auto_effects(configured)`（既定と利用者の設定の集合の和。既定はエフェクトなし、`Console.Write`、`Log`、`State`、`Process.Exit`。設定に `Log` を書いても集合として扱う）。`agent::SessionSafety.scratch_auto_effects: Vec<String>`（`/new` で固定する）。`rewind::CheckpointReason::BenitoiteScratch`（戻せないものに数える）。
- `config::UserConfig.restricted.allowed_domains: Vec<String>` と `config::UserConfig.restricted.relay_loopback_port: RelayLoopbackPort`。`RelayLoopbackPort(Option<u16>)` は 1〜65535 の整数だけを受け付け、`get(self) -> Option<u16>` で読む。`agent::SessionSafety.relay_loopback_port: Option<u16>` は `/new` と枝分けの間で固定し、`cli::ExecArgs.relay_loopback_port: Option<u16>` は制限モードの `exec` だけが受け付ける。門は `NetworkGate::restricted` の引数でこの値を受け取る。

### エフェクトの確認の画面（P2-10）

- `approval::ApprovalFacts.restricted: Option<RestrictedFacts>`（`serde(default, skip_serializing_if)`）。`RestrictedFacts { writable: Vec<PathBuf>, network: RestrictedNetwork, process_run: bool, http_connect: bool, relay_loopback_port: Option<u16>, programs: Vec<PathBuf> }`。`network` は `None`・`Relay`・`AllIp` の三つの値で、`http_connect` は前の確認と今回の報告の和が `Http.Connect` を含むかであり、`Http.Listen` と `Http.Connect` を両方含むときに、接続先が限られないことを示すために真になる。前の確認と今回の報告の和から `tools/benitoite_process.rs` で作る。`context.run` がなければ `None`。
- `ui/tui/text.rs` の `effect_description(Effect)`（v0.0.15 の Skill の表の写し。`Process.Run` は ` (name them)` を除く）。事実の並びは `Targets` → `Entry`（`ApprovalKind::Effects` のときだけ）→ 読まないファイルの取り込み → `Effects`（`+` を先に）→ `Sandbox` → `Programs`（`process_run` のとき）→ `Shell`。`Added effects` の行はない。確認の事実のパスは、改行とタブを `\x0a`・`\x09` にして一行にする。

### `doctor` の処理系の項目（P4-10）

- `cli/doctor/processor.rs`: 項目 `benitoite.discovery`・`benitoite.executable`（説明に `sha256=`）・`benitoite.version`（`version`、`build` の `commit`・`dirty`・`target`。`null` は `unknown`）・`benitoite.skill`（`contentHash`）。JSON の行の形は変えない。
- 規則の確かめ（`probe.rs`）は `/bin/sh` を拒んだ後に処理系の `--version=json` を問い合わせと同じ `restricted_policy` で起動し、標準出力 1 MiB・標準エラー 64 KiB で打ち切る。処理系がないか形が通らないときだけ `benitoiteh` 自身で確かめ、要約の文でそのことを示す。版と Skill は規則の確かめが通ったときだけ `QueryLauncher::Sandboxed` で問い合わせ、示したハッシュと問い合わせた実行ファイルのハッシュが違えば `unavailable` にする。

### `create_project`（P4-11）

- `tools::ToolId::CreateProject`（制限モードだけ。`benitoite_reference` と `web_fetch` の間）。`approval::ApprovalKind::CreateProject`（事実は `facts.path`）。答えのキーは `y`・`n`・`m`。
- `AgentConfig.project_parent: Option<PathBuf>`、`ExecArgs.project_parent`（`exec` の制限モードだけ。直下だけを許す）。`AgentEvent::ProjectDirChanged { project_dir }`（記録は `Record::ProjectDirChanged`）。
- 切り替えは、失敗しうる値（巻き戻しの記録の根、`Environment::with_project` の結果など）を先に作ってから、出来事の記録と `ToolContext` の切り替え（プロジェクト、`ExcludeRules::rebased`、読んだ版の消去、`RunContext.locations.project`、`Processor::set_project`）、`CheckpointRecorder::restart`、確認したエフェクトと検査の回数の消去、`environment_changes` を行う。`CheckpointRecorder::new` は最後の `ProjectDirChanged` より前の時点を捨てる。
- 確認の前の判定は、場所の規則を有無より先に当て、範囲の外の有無や実のパスを誤りの文に出さない。

### ACP 対応（P5-53〜P5-56）

- `config::environment`（P5-53）: `T3_ACP_MCP_` と `T3CODE_`（ASCII の大小文字を区別しない）で始まる環境変数を `remark_child_environment` で強制除外し、`EnvironmentRules::parse` で `set` または `*` を含まない `allow` に書いたときは設定の誤りとして拒む。
- `sandbox::proxy`（P5-53）: `ProxyRun` の終了状態（`finished`）と、確認の応答の採用・許可集合（`allowed`・`NetworkGate.session`・`declined`）の更新を同一の錠のもとで直列化し、`finish()` の後に届いた遅れた応答がセッションのドメイン許可を広げないようにする。錠を持ったまま確認の返事や I/O を待たない。
- `cli::args`・`cli::exec`・`agent`・`approval`・`tools`（P5-54）:
  - `cli::args::Entrypoint::{Tui, Exec, Acp}`、`RuntimeApprovalPolicy::{Tui, NeverOnly, Acp}`、`PreparationPolicy { startup_confirmations, runtime_approval, preapproval_options, network_proxy_prompts, askpass }`、`ExecArgs.entrypoint`、`ExecArgs::parse_acp` で準備の方針を 5 項目に分離する。`agent::PreapprovalOverflow::{Deny, Ask}` を `AgentConfig.preapproval_overflow` に持ち、`Agent::connect_network_prompts(&self, prompts, wake: Option<approval::WakeCallback>)` で `Tui` と `Acp` の両方から `NetworkGate` へ確認のチャネルをつなぐ。
  - `approval::ApprovalAnswer` に `pub remember_effects: bool`、`ApprovalAnswer::new`、`ApprovalAnswer::approved_once` を加え（TUI の `[y]` と ACP の `allow_always` は真、ACP の `allow_once` は偽）、`tools::Invocation.call_approved_effects: Option<&'a approval::ConfirmedEffects>` でその呼び出し 1 回限りの承認済みエフェクト集合を承認直後の再実行（再検査）へ渡す（この型は前からの食い違いを直した）。
  - `agent::StopReason::{Completed, Cancelled, MaxTurns, MaxRunTokens, Failed { kind, message }}` を `RunReport.stop_reason` に持たせ、診断の英文を解析せずに ACP の `stopReason` を決める。
  - `tools::process_image_bytes`・`ToolContext::attach_image_bytes` および `RunControl.inline_images: Vec<(Vec<u8>, String)>` で、base64 復号後の画像のバイト列と MIME 型を `benitoiteh __image` のサンドボックス補助に通して検証・縮小し `objects/` に保存する。
- `cli::acp`・`ui::acp`（P5-55）: `benitoiteh acp [オプション]`（`cli::acp::run`）と CLI 非依存の ACP 版 1 通信層（`ui::acp::run`、`AcpBackend`、`AcpApprover`、`AuthMethod`、`InitializeInfo`、`PreparedSession`、`BackendError`）。1 行 16 MiB 上限の読み取り、有界 256 行の非ブロッキング出力チャネル（`try_send`）、確認の台帳（単調増加する要求 ID `"bh-perm-<n>"`、TUI と共有する `ui::tui::approval_fact_entries`・`sanitize_fact_text` による事実全文の `rawInput.command` と `content` 格納、`kind` の `execute`/`edit`/`fetch` 限定、未提示 `optionId` の `Denied` 処理、完了済み ID への遅延・重複応答の無視）、取り消し・EOF・出力障害の 5 段の終了手順。

### `provider`（P1-01、P1-02）

- 共通の形（`provider::types`、`provider` から再公開）: `Destination { provider, base_url, model }`、`AdapterKind`、`Conversation { items }`、`Item::{UserMessage, AssistantTurn, ToolResult}`、`UserMessage { parts: Vec<UserPart> }`（`UserPartKind::{Environment, Request, Steering}`）、`AssistantTurn { parts, raw_items, finish_reason, usage }`、`AssistantPart::{Text, Reasoning, ToolCall}`、`RawItems { destination, adapter, items }`、`ToolCall { id, provider_id, provider_item_id, name, arguments, raw_arguments }`、`ToolResult { id, provider_id, text, is_error }`、`Usage`（各項目 `Option<u64>` と `raw`）、`FinishReason::{Completed, ToolCalls, OutputLimit, Refusal(String), Error, Cancelled, Disconnected}`、`StreamEvent`、`ProviderError`、`Capabilities`。
- `anthropic-messages`（P1-02）: `AnthropicAdapter::new(destination, capabilities, api_key)`、`build_request(conversation, system, tools, RequestOptions { effort, previous_last_item, disable_tools })`、`stream(&HttpClient, &request) -> AnthropicStream`。`AnthropicStream` は `cancellation()`・`poll(wait) -> Vec<StreamEvent>`・`finish() -> AssistantTurn` を持つ。誤りは `AnthropicError` で、`classification() -> ProviderError` でループの扱いを決める。SSE のイベントを読む部分は `AnthropicAssembler`（`read_event`・`is_finished`・`finish`）。P1-03 のアダプタは同じ形に揃える。
