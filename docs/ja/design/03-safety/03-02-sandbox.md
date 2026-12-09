# OS のサンドボックス

> この文書は、[英語版](../../../design/03-safety/03-02-sandbox.md)（`docs/design/03-safety/03-02-sandbox.md`）の日本語の訳である。訳の元: 英語版 `docs/design/03-safety/03-02-sandbox.md`（blob `f67509fd1bceb79776a270181bba97aaff0710f7`）。英語版を正とし、食い違うときは英語版に従う。

- 状態: 確定
- 未決事項: （docs/todo の TODO-424）、（docs/todo の TODO-433）、（docs/todo の TODO-469）、（docs/todo の TODO-473）

## 目的と範囲

本章は、`benitoiteh` が子プロセス（Benitoite の処理系と、通常モード（normal mode）のシェルのコマンド）に掛ける OS のサンドボックス（OS sandbox）を定める。対象は、対応する OS、サンドボックスの掛け方、モードごとの方針（読み書きの範囲、ネットワーク、起動できるプログラム）、制限モード（restricted mode）で実行を許すプログラムの規則である。サンドボックスが支える保証は[セキュリティモデル](03-01-security-model.md)で、範囲の外に出る要求の承認は[利用者の確認](03-03-approval.md)で定める。

## 前提

- Codex CLI は、macOS で `/usr/bin/sandbox-exec`（Seatbelt）を、Linux で bubblewrap と seccomp を使う。Landlock は古い経路として残しているが、ファイルシステムを制限する方針では使わない（[先行事例](../08-appendix/08-01-prior-art.md)）。DeepSeek Harness は、macOS で Seatbelt、Linux で bubblewrap か Landlock を使い、掛けられないときは実行を拒む。Pi はサンドボックスを持たず、コンテナや仮想機械の中で動かすことを勧める。Claude Code の sandbox-runtime と Gemini CLI も、Linux で bubblewrap を使う（[Linux のサンドボックスの検討の記録](../08-appendix/08-04-linux-sandbox.md)）。
- 2026-10-16 に、手元の macOS 27.0.1（arm64）で次のことを確かめた。`/usr/bin/sandbox-exec` があり、`(deny process-exec)` の後に `(allow process-exec (literal "/bin/bash"))` を置いた方針で `/bin/bash` を起動すると、その `bash` が起動しようとした `/bin/ls` と `/usr/bin/python3` は `Operation not permitted` で拒否された。つまり、実行の許可は、サンドボックスの中のプロセスの子孫にも及ぶ。
- Benitoite の処理系は、Linux 向けには musl の静的リンクのビルドを対象の一つにしている（Benitoite の `deny.toml` の対象の一覧に `x86_64-unknown-linux-musl` と `aarch64-unknown-linux-musl` がある）。

## 仕様

### 対応する OS

【決定】試作が対応する OS は、macOS（arm64）と Linux（x86_64 と aarch64）とする。Windows は対象外とする。理由: 設計者の作業の環境は macOS であり、Benitoite の処理系が対象とする OS も macOS と Linux である。Windows のサンドボックス（制限付きトークンなど）は作りが大きく異なり、試作の範囲を超える。

### サンドボックスの掛け方

【決定】子プロセスは、`benitoiteh` 自身を補助のプロセス（sandbox helper）として起動し、補助のプロセス（sandbox helper）がサンドボックスを自分に掛けてから目的のプログラムを起動する形で起動する。macOS と、サンドボックスを掛けない Linux では `exec` し、Linux のサンドボックスの中では補助のプロセス（sandbox helper）が目的のプログラムを子として起動して回収する（後述の「子プロセスの後始末」）。

```text
benitoiteh __sandbox <方針の JSON> -- <プログラム> <引数...>
```

`benitoiteh` は、子プロセスのほかに、`read` が大きな画像を縮める処理も、自分を補助のプロセス（sandbox helper。`benitoiteh __image`）として、この形でサンドボックスの中で起動して行う（[道具](../01-agent/01-03-tools.md)の「画像のファイルの読み取り」）。

- macOS では、サンドボックスの補助のプロセス（sandbox helper）を使わず、`/usr/bin/sandbox-exec -p <方針> -D<名前>=<値>... -- <プログラム> <引数...>` で起動する（端末から切り離すための小さな補助は挟む。後述の「端末からの切り離し」）。`sandbox-exec` のパスは固定し、`PATH` から探さない。理由: Codex CLI と同じく、`PATH` に置かれた偽の `sandbox-exec` を起動しないためである。パスの値（書ける場所（writable roots）など）は `-D` の引数で渡し、方針の文に埋め込まない。理由: パスに方針の文法の文字が含まれても、方針の意味が変わらないようにする（Codex CLI と同じ作り）。
- Linux では、`benitoiteh` が bubblewrap（`bwrap`）を起動し、bubblewrap が名前空間とファイルシステムの見え方を作った中で、`benitoiteh` 自身を補助のプロセス（sandbox helper）として起動する。補助のプロセス（sandbox helper）は、自分に制限を掛けてから目的のプログラムを起動する。理由: 子プロセスを作った直後（`fork` の後、`exec` の前）に Rust の処理を走らせると、多くのスレッドを持つプロセスでは確保の待ちで止まるおそれがある。いったん自分を起動し直せば、普通の単一のスレッドのプロセスとして規則を掛けられ、`unsafe` の `pre_exec` も要らない。Codex CLI も、bubblewrap の中で自分を補助として起動し直し、seccomp を掛ける。
- 補助の実行ファイルが書ける場所（writable roots）の外にあることの検査は、正規化する前のパスで行う。製品の起動は `current_exe` を正規化して渡すので通常は問題にならないが、公開の `SandboxCommand` の入口では、書ける場所（writable roots）の外のリンクが中を指す場合に検査を逃れる。補助に渡す方針の JSON の検証は、`.git` と `.benitoiteh` を必須にするが、`.agents` は必須にしない。通常の起動では、親が `.agents` を含む方針を作り、`write_agents` のときだけ外す。

```text
<設定の bubblewrap（既定 /usr/bin/bwrap）> <見え方の引数...> -- <benitoiteh> __sandbox <方針の JSON> -- <プログラム> <引数...>
```

【決定】Linux では、bubblewrap、Landlock、seccomp の三つを重ねて使い、役割を次のとおり分ける。2026-10-17 に設計者が決めた。

| 仕組み | 役割 |
|---|---|
| bubblewrap | 名前空間を作り、読ませない場所を覆い、書ける場所（writable roots）の中の守る場所（protected paths）を読み取りだけにする（後述の「Linux のファイルシステムの見え方」） |
| Landlock | 起動できるプログラムを限る（実行の権利）。書ける場所（writable roots）の外への書き込みを拒む。読める範囲を限る方針では、読み取りの権利も限る |
| seccomp | ソケットと、ほかの危険な呼び出しを拒む（後述の「方針の要素」） |

理由: 書ける場所（writable roots）の下の一部を除く規則は、Landlock では表せず（後述の Landlock の限界）、マウントの名前空間が要る。Codex CLI、Claude Code の sandbox-runtime、Gemini CLI も、Linux で書ける場所（writable roots）の中の守る場所（protected paths）を bubblewrap のマウントで表している。マウントの名前空間を `benitoiteh` が自分で作ると、`unsafe` の関数（`rustix` の `unshare_unsafe`）が要り、bubblewrap の一部を作り直すことになる。bubblewrap が名前空間を作れば、`benitoiteh` は `unsafe` なしに書ける。検討した形と、ほかのハーネス（harness）の作りは[Linux のサンドボックスの検討の記録](../08-appendix/08-04-linux-sandbox.md)に書く。

【決定】bubblewrap は、利用者が配布物から導入したものを使い、試作には同梱しない。`PATH` からは探さず、既定は `/usr/bin/bwrap` とし、NixOS（`/nix/store/...`、`/run/current-system/sw/bin/bwrap`）・GNU Guix（`/gnu/store/...`、`/run/current-system/profile/bin/bwrap`）・Homebrew on Linux（`/home/linuxbrew/.linuxbrew/bin/bwrap`）など `/usr/bin` の外に置く環境向けに利用者の設定 `[sandbox]` の `bubblewrap`（絶対パスのみ、プロジェクトの設定ファイルでは不可）で明示的に指定できる（2026-11-16 に設計者が決定した）。理由（同梱しないこと）: 試作の間は配布物を作らない（[クレートの構成](../06-impl/06-01-crate-structure.md)の「対象の環境」）。Codex CLI は bubblewrap を同梱するが、同梱すると配るものと版の管理が増える。理由（`PATH` から探さないこと）: `sandbox-exec` と同じく、`PATH` に置かれた偽の `bwrap` を起動しないためである。起動の直前には正規化したパス（シンボリックリンク解決先を含む）が書ける場所（writable roots）の外にある通常ファイルであることも確かめる。なお、`bubblewrap 0.12.0`（Fedora 45 および Alpine 3.22 コンテナで実測）にはカーネルの `ARG_MAX` や `--args FD` の利用に関わらず「最大 9,000 引数」の上限（`bwrap: Exceeded maximum number of arguments 9000`）があり、特権を持たない利用者の名前空間の作成を制限する環境については、実機の Debian GNU/Linux 13 環境（AppArmor 有効、`kernel.unprivileged_userns_clone = 1`、標準の `bwrap` プロファイル制限なし）では `bwrap 0.12.0` がそのまま動く一方、Ubuntu 24.04 等の `apparmor_restrict_unprivileged_userns` が有効な環境は実機がないため、`doctor` および起動時検査が `bwrap` の標準エラーを出して安全側に止める（[設定ファイル](../05-interface/05-01-cli.md)）。

【決定】bubblewrap について、次のことを起動のときに確かめ、満たさなければ掛けられないものとして扱う（後述の「サンドボックスを掛けられないとき」）。

- 絶対パスの指定であり、正規化した先が書ける場所（writable roots）の外の通常ファイルであること。
- 版が 0.8.0 以上であること（`bwrap --version` の出力）。理由: 使う指定のうち最も新しい `--disable-userns` が 0.8.0 で加わった。`--as-pid-1` と `--cap-drop` は 0.2.0、`--tmpfs` に掛かる `--perms` は 0.5.0 で加わった（[bubblewrap のリリースの説明](https://github.com/containers/bubblewrap/releases)）。
- setuid の印がないこと。理由: setuid で導入された bubblewrap は、特権を持つ形の別の処理で動く（`--overlay` などを使えない。0.11.0 のリリースの説明）。試作はその形で確かめていない。

【決定】bubblewrap には、全体の指定に `--cap-drop ALL` を加える（2026-10-17 に設計者が承認した）。理由: 2026-10-17 に、rootless の podman の中の root（bubblewrap 0.12.0）で、`--unshare-user` の中のプロセスが呼び出した側の特権（`CAP_DAC_OVERRIDE`、`--cap-add SYS_ADMIN` で起動した podman では `CAP_SYS_ADMIN` も）を持ったままであることを確かめた。読ませない場所の覆いは空なので、権限 000 を越えて読まれても秘密は出ないが、特権を残す理由がない。`--cap-drop ALL` を加えると、root でも root でない利用者でも、中のプロセスの有効な特権が空になった。ただし、bubblewrap 0.11.0 は、root で動かしたときに特権を外す `capset` が `EPERM` で失敗しても、誤りにせずに続ける（`bubblewrap.c` の `drop_all_caps`）。【決定】補助のプロセス（sandbox helper）は、目的のプログラムを起動する前に、自分の特権の集合（有効、許可、継承、アンビエント）が空であることを確かめ、空でなければ動かさない。2026-10-17 に、版と setuid の印の確かめを、起動のときの確かめと、子プロセスの準備（制限モード（restricted mode）の起動も通る）の両方で行う形にした。x86_64 の Linux 7.2.9 の rootless の podman（bubblewrap 0.12.0）で、root でない利用者と root のどちらでも、サンドボックスの中のプロセスの特権が空であることを確かめた。

【決定】Linux の補助のプロセス（sandbox helper）は、次の順に処理する。

1. 引数の `__sandbox` を、設定ファイルの読み込みなどの通常の起動の処理より前に見分け、方針の JSON を検証する。
2. 標準入力・標準出力・標準エラー出力のほかに開いたファイル記述子がないことを確かめる（`/proc/self/fd` の一覧で）。あれば失敗とする。
3. `no_new_privs` を設定する。
4. Landlock の規則を掛ける。
5. seccomp のフィルタを掛ける。
6. 目的のプログラムを `exec` する。

- どの段階で失敗しても `exec` せず、決まった終了状態と、標準エラー出力の一行で失敗を示して終わる。親は、この終了状態を、その道具（tool）の呼び出しの誤りとして LLM と利用者に示し、セッションは止めない。サンドボックスを掛けられるかは、起動のときに補助のプロセス（sandbox helper）を一度試して判定する（後述の「サンドボックスを掛けられないとき」）。理由: スクリプトは `Process.Exit` で任意の終了状態で終われるので、同じ終了状態を偽れる。偽った終了状態でセッションを止めると、LLM の出力だけで利用者の作業を止められる。呼び出しの誤りとして扱えば、偽っても、その呼び出しが失敗に見えるだけである。
- `no_new_privs` を先に設定するのは、特権を持たないプロセスが Landlock の規則を掛けるには `no_new_privs` が要るからである（[Landlock の文書](https://docs.kernel.org/userspace-api/landlock.html)。seccomp のフィルタも同じ）。規則を掛けた後に `no_new_privs` を設定する新しい指定は、2026-10-16 の時点でリリースされたカーネルの文書になく、使わない。
- 余分なファイル記述子を許さないのは、親から引き継いだ開いたファイルやソケットが残ると、パスの規則を掛けても、それを通して範囲の外を操作できるからである。閉じる代わりに確かめるのは、番号で記述子を閉じる `rustix` の関数が `unsafe` だからである（[rustix の文書](https://docs.rs/rustix/latest/rustix/io/fn.close.html)）。親は、子に渡す記述子に、Rust の標準のライブラリと同じく close-on-exec の印を付けて開き、標準入出力のほかを渡さない。
- 補助のプロセス（sandbox helper）は名前空間を作らない。名前空間とマウントは、補助のプロセス（sandbox helper）を起動する前に bubblewrap が作る。bubblewrap には、記述子で内容を渡す引数（`--ro-bind-data` など）を使わない（後述の「Linux のファイルシステムの見え方」）。
- 補助のプロセス（sandbox helper）は、利用者もサンドボックスの中のプロセスも起動できる。しかし、掛けた規則（`no_new_privs`、Landlock、seccomp）は外せず、後から重ねて狭めることしかできないので、補助のプロセス（sandbox helper）を起動し直しても制限は弱まらない。
- Landlock の規則を掛けたスレッドは、`mount` と `pivot_root` でファイルシステムの見え方を変えられない（[Landlock の文書](https://docs.kernel.org/userspace-api/landlock.html#filesystem-topology-modification)）。bubblewrap にも、入れ子のユーザの名前空間を作らせない指定（`--disable-userns`）を渡す（[bubblewrap の説明](https://github.com/containers/bubblewrap/blob/main/bwrap.xml)は、この指定で見え方を組み替えられなくなるとする）。理由: サンドボックスの中のプロセスが、bubblewrap が作った読み取りだけのマウントの上に、書けるマウントを重ねることを防ぐ。マウントを外せないことは、テストで確かめる（[テスト](../07-quality/07-01-testing.md)の「安全の性質のテスト」）。

【決定】起動できるプログラムは Landlock の実行の権利で限る。理由: Landlock は、実行できるファイルを限る規則を持ち、制限モード（restricted mode）の「起動できるプログラム」の規則を直接書ける。Landlock の実行の権利は、動的リンクのローダの扱いを含めて期待どおりに働く。2026-10-17 に、x86_64 の Linux 7.2.9（Landlock の ABI の版 10）の rootless の podman の中で、次のことを確かめた。

- 実行の権利を与えたプログラムだけを起動でき、その制限は子孫のプロセスにも及ぶ。書ける場所（writable roots）に置いたプログラムは起動できない。
- 動的リンクのプログラム（`alpine:3.22` の `/bin/sh`）は、そのプログラムに実行の権利を与えても、ローダ（`/lib/ld-musl-x86_64.so.1`）に権利がなければ起動できない。カーネルが ELF のインタプリタを実行のために開くときに、Landlock が実行の権利を調べるからである。
- ローダに実行の権利を与えると、実行の権利のないプログラムも、ローダの引数に渡して動かせる。ローダは対象を読み取りとして開き、メモリに写すからである（後述の「制限モードで実行を許すプログラム」の懸念のとおり）。

読み取りの規則の権利には、実行の権利を含めない。理由: Landlock は、同じ層でパスに掛かる規則のどれかが権利を与えれば許すので、読み取りの規則に実行の権利が混ざると、実行を許すプログラムの一覧を迂回できる（[Landlock の文書](https://docs.kernel.org/userspace-api/landlock.html#layers-of-file-path-access-rights)）。`landlock` クレートの `AccessFs::from_read` は実行の権利（`Execute`）も含むので、読み取りの規則には使わない（`landlock-0.4.7/src/fs.rs`）。

Apple の `container` の既定のカーネル（6.18.15）は Landlock を有効にしてビルドされておらず（`CONFIG_SECURITY_LANDLOCK` が無効）、その中では Landlock を使えなかった。seccomp は使えた。

Landlock には、次の限界がある。

- Landlock の規則は許可だけを並べる形であり、一つの規則はディレクトリの下全体に及ぶ。このため、「全体を読めるが `~/.ssh` は読ませない」と「プロジェクトに書けるが `.git` には書かせない（まだなくても作らせない）」を、そのままでは表せない。そこで、この二つは bubblewrap のマウントで表す（後述の「Linux のファイルシステムの見え方」）。
- ファイルを実行の権利なしにメモリに写して実行する操作（`mmap` の `PROT_EXEC`）を限らない。
- Unix ドメインのソケットを限る規則は、新しい ABI にしかない。名前のない（abstract）ソケットを限る指定は ABI 6（Linux 6.12）から、パスを持つソケットへの接続と宛先付きの送信を限る権利（`LANDLOCK_ACCESS_FS_RESOLVE_UNIX`）は ABI 9（Linux 7.1）からである（[Landlock の文書](https://docs.kernel.org/userspace-api/landlock.html)。カーネルの版は、[Linux 6.11](https://www.kernel.org/doc/html/v6.11/userspace-api/landlock.html)・[6.12](https://www.kernel.org/doc/html/v6.12/userspace-api/landlock.html)・[7.0](https://www.kernel.org/doc/html/v7.0/userspace-api/landlock.html)・[7.1](https://www.kernel.org/doc/html/v7.1/userspace-api/landlock.html) の文書を比べて 2026-10-16 に確かめた）。Codex CLI が Landlock から bubblewrap に移した理由も、Unix ソケットを隔てられないことである（[先行事例](../08-appendix/08-01-prior-art.md)）。

ソケットは、どのカーネルでも使える seccomp で拒み、Landlock の Unix のソケットの規則は、使えるときに重ねて掛ける（後述の「方針の要素」）。

### Linux のファイルシステムの見え方

【決定】bubblewrap に渡す見え方は、Codex CLI の作りに倣い、次のとおりとする（[Linux のサンドボックスの検討の記録](../08-appendix/08-04-linux-sandbox.md)）。2026-10-17 に設計者が決めた。

- **全体**: ファイルシステムの全体を読み取りだけで見せ（`--ro-bind / /`）、`/dev` と `/proc` は新しく作る（`--dev /dev`・`--proc /proc`）。ユーザ、プロセスの番号、IPC の名前空間を新しく作る（`--unshare-user`・`--unshare-pid`・`--unshare-ipc`）。IP の通信を許さないときは、ネットワークの名前空間も新しく作る（`--unshare-net`）。端末のセッションを分け（`--new-session`）、親が終われば中のプロセスも終わらせる（`--die-with-parent`）。中のプロセスの特権を外す（`--cap-drop ALL`。「サンドボックスの掛け方」の bubblewrap の確かめ）。理由（`/proc`）: 外のプロセスの番号の名前空間の `/proc` を見せると、`/proc` の下の特別なリンクを通してマウントを回り込みうる（DeepSeek Harness の説明）。理由（`--new-session`）: 端末に入力を差し込む操作で、サンドボックスの外のシェルにコマンドを打たせることを防ぐ（[bubblewrap の説明](https://github.com/containers/bubblewrap/blob/main/bwrap.xml)）。
- **書ける場所（writable roots）**: 書ける場所（writable roots）ごとに、書ける形で重ねる（`--bind <場所> <場所>`）。Landlock の規則では、書ける場所（writable roots）に、作成・削除・名前の付け替えを含む書き込みの権利をすべて与える。守る場所（protected paths）は、後述のとおり読み取りだけのマウントで守るので、Landlock の規則からは除かない。Landlock の権利のうち、ディレクトリをまたぐリンクと名前の付け替えの権利（`LANDLOCK_ACCESS_FS_REFER`）は、扱うと指定しない層でも既定で拒否される（[Landlock の文書](https://docs.kernel.org/userspace-api/landlock.html)）。補助のプロセス（sandbox helper）は Landlock の規則を二つの層で掛けるので、どちらの層でも書ける場所（writable roots）にこの権利を与える。2026-10-17 に、二つ目の層に与えていなかったために、書ける場所（writable roots）の中でもディレクトリをまたぐ付け替えが `EXDEV` で拒否されていたことを見つけて直した。
- **書ける場所（writable roots）の根の直下の守る場所（protected paths）**: 書ける場所（writable roots）の根の直下の `.git`・`.benitoiteh`・`.agents`（後述の「.agents の守り」）は、あってもなくても守る。あるときは、読み取りだけで重ねる（`--ro-bind`）。`.git` が別の場所を指すファイル（`gitdir:` の行）であれば、指す先が書ける場所（writable roots）の中にあるときは、指す先も読み取りだけで重ねる。まだないときは、権限 555 の空の tmpfs を、読み取りだけでその名前にマウントする（`--perms 555 --tmpfs <場所> --remount-ro <場所>`）。サンドボックスの中からは、その名前のディレクトリがすでにあるように見え、中に書けない。マウントの場所なので、名前の付け替えと削除もできない（[rename(2)](https://man7.org/linux/man-pages/man2/rename.2.html) の `EBUSY`）。
- **入れ子の守る場所（protected paths）**: 根の直下より深い守る場所（protected paths）は、子プロセスを起動するときにすでにあるものだけを、読み取りだけで重ねる。探す深さは、既定で根から 3 段（`a/b/.git` まで）とし、シンボリックリンクを辿らない。名前は ASCII の大文字と小文字を区別せずに比べる。理由（すでにあるものだけ）: まだない入れ子の守る場所（protected paths）は、どの深さに作られるか分からず、前もって塞げない。すでにある入れ子のリポジトリの hooks は、利用者が後で git を使うと動くので守る。理由（深さ）: 子プロセスを起動するたびに書ける場所（writable roots）の木を辿る時間を限る。3 段は Claude Code の sandbox-runtime の既定と同じである。2026-10-17 に辿る時間を測った（x86_64 の Linux 7.2.9、rootless の podman の overlay のファイルシステム、開発のビルド）。項目が 110 の木で 0.88 ms、深さ 3 までに 55,860 の項目がある木で 171 ms（どちらも 20 回の中央値）だった。後者は子プロセスを起動するたびに掛かるが、安全の性質を弱めないため、辿る範囲を狭める（大きなディレクトリを飛ばすなど）ことはしない。リリースのビルドでの時間と、実際のプロジェクトでの時間は、評価のときに測る。
- **守る場所（protected paths）の祖先**: 【決定】入れ子の守る場所（protected paths）と、書ける場所（writable roots）の中にある `gitdir:` の指す先について、書ける場所（writable roots）の根との間にある祖先のディレクトリを、書ける形のまま自分自身へ重ねる（`--bind <祖先> <祖先>`）。親を子より先に重ね、守る場所（protected paths）の読み取りだけの重ねより先に重ねる。書ける場所（writable roots）の根は、もともとマウントの場所なので重ねない。理由: 祖先がマウントの場所でないと、サンドボックスの中のプロセスは祖先の名前を付け替えて、守る場所（protected paths）を元の位置から外せる。空いた位置に新しく作った `.git` は、まだない入れ子の守る場所（protected paths）として保証の外になるので、すでにある入れ子のリポジトリが、hooks を仕込んだリポジトリに置き換わる。祖先をマウントの場所にすると、祖先の付け替えは `EBUSY` で、祖先の中から外へ移す付け替えは `EXDEV` で拒否される（[rename(2)](https://man7.org/linux/man-pages/man2/rename.2.html)）。Claude Code の sandbox-runtime も、守る場所（protected paths）の祖先をマウントの場所にして付け替えを止める（<https://github.com/anthropic-experimental/sandbox-runtime> のコミット `98a4016d27609ed34dd1fb43d23ed6efb6eeeb77` の `src/sandbox/linux-sandbox-utils.ts` の `ancestorPinArgs`）。代わりに、入れ子のリポジトリを含む祖先の中と外の間でファイルやディレクトリを付け替える操作は、書ける場所（writable roots）の中でも `EXDEV` で失敗する。`mv` などは写して消す形に切り替えるが、`rename(2)` だけを使うプログラムは失敗する。安全の性質を弱めないため、この代償を受け入れる。2026-11-02 に、x86_64 の Linux 6.18.44、bubblewrap 0.9.0、Alpine 3.22.7 の rootfs の中の root でない利用者で、祖先を重ねない版では `a/.git` の親 `a` と、gitdir の指す先 `meta/repo` の親 `meta` を付け替えられ、重ねる版では、これらと `a/b/.git` の祖先 `a`・`a/b` のどれも、付け替えも重ねの取り外しもできず、祖先の中には書けることを確かめた。祖先と同じ親の中での付け替えには Landlock の `LANDLOCK_ACCESS_FS_REFER` は関わらない。
- **読ませない場所**: すでにあるディレクトリは、権限 000 の空の tmpfs で覆う（`--perms 000 --tmpfs <場所> --remount-ro <場所>`）。すでにあるファイルは、書ける場所（writable roots）の外に排他に作った権限 000 の空のファイルを、読み取りだけで重ねて覆う（`--ro-bind <そのファイル> <場所>`）。記述子で内容を渡す引数（`--ro-bind-data`）は使わない。理由: 標準入出力のほかの記述子を子に渡さない規則に反し、ほかのスレッドが同時に起動した子にも記述子が漏れうる。どちらも、読み取りそのものが失敗する。読み取りだけで覆うと、空の内容が読めてしまうからである。まだない読ませない場所は覆わない。このため、子プロセスが動いている間にサンドボックスの外で新しく作られた秘密は読めてしまう。
- **書ける場所（writable roots）の中のシンボリックリンク**: 守る場所（protected paths）と読ませない場所に至るパスに、書ける場所（writable roots）の中のシンボリックリンクがあるときは、サンドボックスを掛けずに失敗とする。理由: リンクの今の指す先を覆っても、サンドボックスの中のプロセスがリンクを差し替えれば、覆っていない先を指せる（Codex CLI も同じ理由で失敗とする）。

2026-10-17 に、この見え方を x86_64 の Linux 7.2.9 と bubblewrap 0.12.0（rootless の podman の中の、root でない利用者）で確かめた。根の直下の守る場所（protected paths）は、すでにあるとき、`gitdir:` のファイルのとき、まだないとき、付け替えて作り直すときのどれも書けず、すでにある入れ子の守る場所（protected paths）も書けなかった。読ませない場所は内容も一覧も読めなかった。サンドボックスの中から、これらのマウントを外すことも上に重ねることもできなかった。書ける場所（writable roots）には新しいファイルを作れ、消せ、名前を付け替えて書けた。塞ぐために作らせた空のディレクトリは、子の終了の後に消えた。

根の直下のまだない守る場所（protected paths）は、`.git`・`.benitoiteh`・`.agents` の綴りでだけ塞ぐ。理由: Linux の多くのファイルシステムは大文字と小文字を区別し、そこでは `.GIT` は `.git` と別の名前であり、git は `.git` を探す。

bubblewrap は、まだない場所にマウントするとき、マウントの場所として空のディレクトリを書ける場所（writable roots）に作るので、そのディレクトリはサンドボックスの外からも見える（Claude Code の sandbox-runtime の説明と、Codex CLI の後始末の処理による）。【決定】`benitoiteh` は、子プロセスが終わった後に、塞ぐために作らせたディレクトリが空のまま残っていれば消す。同じ書ける場所（writable roots）で並んで動く子プロセス（同じ `benitoiteh` のものも、別の `benitoiteh` のものも）と、`benitoiteh` が強制終了されたときに残ったものは、次のように扱う。

- 塞ぐ場所ごとに、データのディレクトリの `placeholders/` に、場所の絶対パスのハッシュを名前にした錠のファイルを置く（[CLI と設定ファイル](../05-interface/05-01-cli.md)の「データの置き場所」）。子プロセスを準備するときは、その場所があるかを調べる前に、錠のファイルに共有の錠（`flock` の `LOCK_SH`）を掛け、子プロセスが終わるまで持つ。
- 子プロセスが終わったら、排他の錠（`LOCK_EX | LOCK_NB`）を取れたときだけ、空のディレクトリを消す。取れないときは、ほかの子プロセスがその場所を使っているので消さない。理由: ほかのマウントの名前空間でマウントの場所になっているディレクトリを消すと、その名前空間のマウントが外れ、その子プロセスの塞ぎがなくなる。2026-10-17 に、錠を使わずに消すと、並んで動く子プロセスの中から消した名前の下に書けるようになることを、x86_64 の Linux 7.2.9 で確かめた。錠は、持つプロセスが強制終了されると OS が外す。
- 塞ぐディレクトリを作らせる前に、同じ `placeholders/` に、その場所のパスを書いた記録のファイルを置き、消したら記録も消す。子プロセスを準備するときに、記録のファイルのうち、排他の錠を取れて、場所が空のディレクトリのままであるものを消す。理由: `benitoiteh` が強制終了されると、塞ぐためのディレクトリと記録が残る。残った空の `.git` は守る場所（protected paths）としては働く（すでにあるものとして読み取りだけで重ねる）が、利用者には知らないディレクトリに見える。
- 空でないとき、ディレクトリでないとき、シンボリックリンクのときは消さず、記録だけを消す。理由: 子プロセスが終わった後に、利用者がその名前で作ったものを消さない。
- 錠は、根の直下の守る名前の場所に、まだないときもすでにあるときも掛ける。理由: ほかの子プロセスが作らせた空のディレクトリを、すでにあるものとして重ねた子プロセスも、そのディレクトリを消されると塞ぎを失う。
- `placeholders/` は、どの書ける場所（writable roots）の中にも置かず、group と other の権限がないこと（`mode & 0o077` が 0）を確かめる。700 に限らず、0500 なども受け付ける。実際の錠の作成で失敗しやすい。理由: サンドボックスの中から錠のファイルを差し替えられると、ほかのプロセスが違うファイルに錠を掛けて、動いているサンドボックスのマウントの場所を消せる。中から錠のファイルを読めると、排他の錠を持ち続けて、後の子プロセスの準備を止められる。データのディレクトリは、どの方針でも読ませない場所に入る（後述の「方針の要素」）。
- 錠が退け合うのは、同じ `placeholders/` を使う `benitoiteh` どうしだけである。別の利用者や、別の `XDG_STATE_HOME` で動く `benitoiteh` と同じ書ける場所（writable roots）を使うときは退け合わない。`benitoiteh` が強制終了されたときは、OS が錠を外してから `--die-with-parent` で bubblewrap が終わるまでの短い間に、ほかのプロセスが空のディレクトリを消しうる。どちらも、サンドボックスの中のプロセスからは起こせない。

【決定】Linux では、`benitoite_package_update` の下見だけ、段の場所 S（下見の間だけ `package.bnt` の写しを置くディレクトリ）を根に重ねて `package.bnt` を書かせる。S は、書ける場所（writable roots）の外のセッションの `sandbox/` の下に、推測できない名前（16 バイトの乱数を十六進にした `.benitoiteh-package-stage-<32 桁>`）で権限 700 のディレクトリとして作り、本物の `package.bnt` の内容 B0 を `create_new` で `package.bnt` として書き、元の許可のビットを写す。S は方針の JSON に入れない。親だけが持ち、bubblewrap の準備の引数として渡し、マウントを組む前に次を確かめる。実のパスであること、ディレクトリで自分の所有かつ権限 700 であること、書ける場所（writable roots）とプロジェクトの根のどちらの下にもなく、どちらも含まないこと、中が通常のファイル `package.bnt` だけで固いリンクが一つであること。`replaceable_file` と S の片方だけがあるときは、起動せずに誤りにする。`replaceable_file` の親は、重ねる根（起動の作業ディレクトリ）と等しくなければならない。違えば起動しない。理由: Landlock の書き込みの権利はディレクトリの下全体に及び、根のディレクトリに与えるとプロジェクトのどこにでもファイルを作れる。S を根に重ねれば、本物の根を書ける形にせずに、処理系が置き換える一つのファイルだけの場所を作れる。S を方針の JSON に入れないのは、補助のプロセス（sandbox helper）が JSON を読み戻して同じ検証を通るので、S のパスを入れると、S の外の見え方と食い違うためである。

bubblewrap の引数では、書ける場所（writable roots）の重ねと守る場所（protected paths）の留めの後、読ませない場所の覆いの前に、`--bind S <根>` を置き、続けて根の直下の `package.bnt` 以外の項目を `--ro-bind <根>/<項目> <根>/<項目>` で重ねる。bubblewrap は重ねの元をホスト（元の名前空間）のパスとして解き、重ね先を新しい根の側のパスとして作る（[bubblewrap の説明](https://github.com/containers/bubblewrap/blob/main/bwrap.xml)）。そのため、覆いの後に重ねると覆いが外れる。シンボリックリンクの項目は、同じ指す先を `--symlink` で作り直す。bubblewrap は、項目を重ねるたびに、ホストの S の中にマウントの場所（空のファイル、空のディレクトリ、リンク）を作る。S は下見の終わりにまとめて消す。秘密の名前と守る名前の項目も読み取りだけで重ね、秘密はその後に置く今の覆いで塞ぐ。秘密の名前をこのために判定し直すと、`benitoite_check` が見せるファイルと食い違うためである。項目の一覧は方針の JSON に入れず、親の側の準備で作る。一つの引数の上限（Linux は 32 ページで 128 KiB）と、引数と環境の合計の上限（Linux はスタックの上限の 4 分の 1、6 MiB まで、最低 128 KiB）を超えるときは、項目を落とさずに起動を誤りにする（[execve(2)](https://man7.org/linux/man-pages/man2/execve.2.html)）。この検査は引数・JSON・固定の予備だけを数え、環境の大きさを数えない。環境を含む合計が上限を超えると、`execve` のときに失敗する。スタックの上限が既定の 8 MiB で、見積もりの枠が 2 MiB のとき、根のパスの長さが 64 バイトなら約 10,500 項目、180 バイトなら約 4,700 項目で合計の上限に当たる（項目名を 10 バイトとした見積もり）。この上限の扱いは 2026-12-05 に設計者が受け入れた（上限を超えたら、項目を落とさずに道具（tool）の誤りにする）。`--args` のように記述子で内容を渡す引数は使わない（前述の「サンドボックスの掛け方」）。

【決定】Linux の下見の見え方では、`<根>` に与える Landlock の権利を `LANDLOCK_ACCESS_FS_MAKE_REG`・`LANDLOCK_ACCESS_FS_WRITE_FILE`・`LANDLOCK_ACCESS_FS_REMOVE_FILE` だけにする。理由: 処理系の `replace_file_with` は、同じディレクトリに一時ファイルを作り、書いて、元の許可のビットを写してから `rename` する。必要なのは通常のファイルの作成と書き込み、置き換えるファイルの削除であり、ディレクトリ・シンボリックリンク・FIFO・ソケット・デバイスの作成は要らない。同じディレクトリの中の `rename` には `LANDLOCK_ACCESS_FS_REFER` は要らない。`<根>` を開けないときは、見つからない場所を飛ばす扱いを使わずに誤りにする。権利は読み取りだけで重ねた項目の下にも及ぶ。その下の通常のファイルへの書き込みは、読み取りだけのマウントが `EROFS` で止める。しかし、Linux の読み取りだけのマウントの検査は通常のファイルの書き込みにだけ掛かり、既存の FIFO を書き込みで開く操作には掛からない。そのため、`<根>` の下の既存の FIFO には、Landlock の `WriteFile` の権利で書き込みで開ける。ソケットは `open(2)` で開けず（`ENXIO`）、接続は IP の通信を許さない方針では seccomp が `socket` と `connect` を拒む。デバイスは `nodev` のマウントなので開けない。FIFO・ソケットの作成は、`MakeReg` だけを与えているので Landlock が拒む。FIFO へのこの振る舞いは 2026-12-05 に設計者が受け入れ、塞がないと決めた。理由: 処理系は利用者のコードを実行しないので危険は小さい。ディレクトリをまたぐ名前の付け替えとリンクは、`refer` を与えていないので拒む（[Landlock の文書](https://docs.kernel.org/userspace-api/landlock.html)）。

【決定】bubblewrap の起動の失敗（終了状態 1 と、処理系の診断の JSON でない標準エラー）は、処理系の診断として読まず、「下見の見え方を作れなかった」の道具（tool）の誤りにする。理由: 根の直下の項目の一覧を作った後に項目が消えると、bubblewrap が重ねの元を見つけられず、処理系を起動する前の失敗になる。その標準エラーを処理系の診断として読むと、書かなかった理由を取り違える。一覧を作った後に増えた項目は、S にも重ねにも現れないので、見えないだけである。

根の直下の項目の一覧を作ってから bubblewrap が重ねるまでの間に、サンドボックスの外のプロセスが項目をシンボリックリンクに置き換えると、覆いが外れうる。これを「根の外の変更との競合」として扱う。起こせるのは、同じ利用者でサンドボックスの外で動くプロセスだけであり、`benitoiteh` は利用者の同時の変更を防がない。下見の前に一覧と実のパスを照らす検査では、この短い間の変更までは防げない。

【決定】項目の数が増えると、bubblewrap が重ねるたびにマウントの一覧を読むので、下見の費用は項目の数の二乗で増える。x86_64 の機械で、250 項目 0.6 秒、500 項目 2.1 秒、1,000 項目 7.7 秒、2,000 項目で 30 秒の上限に当たった。上限に当たると、項目を落とさずに時間切れの誤りになる。この遅さを受け入れ、overlayfs には作り直さない（2026-12-05 に設計者が決めた）。理由: 1,000 項目の下見は上限に収まり、項目を落とさないという安全の性質を変えずに済む。

退けた案:

- 根を書ける形で重ね、`package.bnt` 以外の項目を読み取りだけで重ねる案。根の直下に新しい名前のファイルを作れてしまい、本物の根に残る。
- overlayfs を使う案。bubblewrap とカーネルの版の前提が増え、S を捨てるだけの目的に対して確かめることが増える。

Linux の守る場所（protected paths）の保証は macOS より狭い。子プロセスが新しく作った入れ子の守る場所（protected paths。`sub/.git`）と、根から 3 段より深いところにすでにある守る場所（protected paths）は、Linux では OS のサンドボックス（OS sandbox）で守らない（[セキュリティモデル](03-01-security-model.md)の「Linux での保証の範囲」）。LLM の道具（tool。`write`・`edit`）は、どの OS でも、どの深さの `.git` と `.benitoiteh` にも書かず、`.agents` には書くたびに確認を受けてから書く（[道具](../01-agent/01-03-tools.md)の「書く道具のパスの規則」）。

### 方針の要素

サンドボックスの方針（sandbox policy）は、次の要素の組み合わせで表す。

| 要素 | 内容 |
|---|---|
| 読める範囲 | 既定はファイルシステムの全体から、読ませない場所を除いたもの |
| 読ませない場所 | 後述の「読ませないホームの場所」と、`benitoiteh` の設定のディレクトリとデータのディレクトリ。XDG の値に依らず、`$HOME/.config/benitoiteh` と `$HOME/.local/state/benitoiteh` も常に候補に加える。macOS も同じパスとする。利用者の設定で足す機能は実装していない（[未実装の案](../proposals.md#読ませない場所を利用者の設定で足すこと)） |
| 書ける場所（writable roots） | プロジェクトのディレクトリ（project directory）と、セッションの一時ディレクトリ（session temp directory）。通常モード（normal mode）では利用者の設定で足せる |
| 置き換える一つのファイル | なし／一つの通常のファイル。macOS では、そのファイルへの書き込みと、同じディレクトリの処理系の一時ファイルの作成・名前の付け替えだけを許す。Linux では、そのファイルを段の場所 S の写しに重ね、S（根として見える）に書き込みの権利を与える。読み取りだけで重ねた項目の下では通常のファイルの書き込みをマウントが止め、既存の FIFO は書き込みで開ける（前述の「Linux のファイルシステムの見え方」） |
| 書ける場所（writable roots）の中の守る場所（protected paths） | `.git`、`.benitoiteh`（プロジェクトの設定のディレクトリ）、`.agents`（エージェントのスキルと設定。後述の「.agents の守り」）。macOS では、書ける場所（writable roots）の下のどの深さにあるものも守り（入れ子のリポジトリの `sub/.git` を含む）、名前は ASCII の大文字と小文字を区別せずに比べ、まだなくても作らせない。Linux では、書ける場所（writable roots）の根の直下のものを、あってもなくても守り、それより深いものは、すでにあるものだけを守る（前述の「Linux のファイルシステムの見え方」） |
| ネットワーク（IP の通信） | 使えない／使える |
| 外部の Unix IPC（external Unix IPC） | 使えない（`danger-full-access` を除くどの方針でも）。macOS で IP の通信を許すときの名前の解決用ソケット（`/private/var/run/mDNSResponder`）を除く |
| 起動できるプログラム | 制限しない／列挙したファイルだけ |

- 【決定】`replaceable_file` は、書ける場所（writable roots）の外にある一つの通常のファイルの置き換えを許す要素である。macOS の Seatbelt で、`(allow file-write* (literal <ファイル>))` と、親のパスを `regex-quote` で引用した `^<親>/\.package\.bnt\.package-[0-9]+$` の許可を作る。この正規表現は SBPL の生の文字列 `#"…"` で書き、閉じる側に `#` を付けない。検証では、実のパスであること、通常のファイルでシンボリックリンクでなく固いリンクが一つであること、最後の名前が `package.bnt` と完全に等しいこと、親がディレクトリであること、どの要素も守る名前に当たらないこと、`require_writable` が真なら `writable` の要素の下にないことを確かめる。パスは今と同じく `-D` の値で渡し、方針の文に埋めない。Linux でも同じ検証を親と補助の両方で通す。補助の中では、`<根>/package.bnt` は S の写しを指す。Linux のマウントでは、この要素の親に S を重ね、Landlock の書き込みの権利を S に与える。読み取りだけで重ねた項目の下では通常のファイルの書き込みをマウントが止め、既存の FIFO は書き込みで開ける（前述の「Linux のファイルシステムの見え方」）。根は `writable` に足さない。理由: 根を `writable` に足すと、`--bind <根> <根>` と Landlock の書き込みの権利で、本物の根のどのファイルにも書けるようになる。この要素を使うのは `benitoite_package_update` の下見だけで、書ける場所（writable roots）を一時ディレクトリ（session temp directory）のまま保つ。実際には、処理系が `package.bnt` のほか、根の直下に通常のファイルを作れる（ディレクトリは作れない）。下見の方針は `write_project` を偽にするので、根の直下のまだない守る場所（protected paths）の tmpfs は置かれない。下見の間は、守る名前の通常ファイルを作れるが、S は下見の終わりに捨てる。
- 【決定】macOS では、置き換える一つのファイルの許可を、書ける場所（writable roots）ごとの `allow` と守る名前の `deny` の組の後ろ、`gitdir` の拒む規則より前に置く。理由: 守る名前の拒否は各書ける場所（writable roots）の下だけに効き、置き換えるファイルは検証で書ける場所（writable roots）の外に限るので、例外を後ろに置いても守る名前を弱めない。`gitdir` の拒否は起動のときに最後に足す。
- 【決定】どの方針でも、`/dev/null` への書き込みを許す（macOS では文字のデバイスであるときに限る。Linux では Landlock の書き込みの権利を `/dev/null` に与える）。理由: 出力を捨てる操作（シェルの `> /dev/null`、Rust の標準のライブラリの `Stdio::null()`）は `/dev/null` を書き込みで開く。2026-10-17 に、Linux の Landlock の規則が書ける場所（writable roots）のほかへの書き込みを拒むため、`Stdio::null()` で子を起動するプログラムが `EACCES` で失敗することを確かめた。Codex CLI も Seatbelt の基本の方針で許している（`codex-rs/sandboxing/src/seatbelt_base_policy.sbpl`。`a45b8cc`）。
- 読ませない場所を設けるのは、LLM が書いたスクリプトやコマンドが、秘密の情報を読んで出力に含め、LLM の提供者（provider）へ送ることを減らすためである。Codex CLI は全体の読み取りを許すが、試作は Benitoite の事前検討（pre-study）の勧め（`File.Read` を許すときは読める場所を限る。ADR 0345 の決定 3）に近づける。
- `.git` を守るのは、hooks を書き込まれると、利用者が後で git を使ったときにサンドボックスの外でプログラムが動くからである。Benitoite の事前検討（pre-study）が git の操作で hooks を起動しないと定めた理由（ADR 0348 の決定 4）と同じ危険である。Codex CLI も `.git` を書ける場所（writable roots）の中で守っている。
- 【決定】ネットワークは、IP の通信と、サンドボックスの外のプロセスとの Unix ドメインのソケットによる通信（外部の Unix IPC（external Unix IPC））に分けて扱う。外部の Unix IPC（external Unix IPC） は、IP の通信を許すときも許さない。理由: 外部の Unix IPC（external Unix IPC） を許すと、D-Bus（`systemd-run --user` など）、コンテナのデーモンのソケット、端末の多重化のサーバに依頼して、サンドボックスの外でプロセスを起動させられる。外のサーバは、子プロセスのサンドボックスを引き継がない。`Http.Connect` の確認で利用者が許すのは IP の通信であり、この依頼までは含まない。
- Linux では、seccomp で、Unix ドメインを含めて IP 以外のソケットの作成（`socket`）を常に拒否する。IP の通信を許さないときは、IP のソケットの作成と、接続・待ち受け・受け付け（`connect`・`bind`・`listen`・`accept`）も拒否する。Unix ドメインのソケットの対（`socketpair`）は、領域が `AF_UNIX` で、種類が `SOCK_STREAM` か `SOCK_SEQPACKET` のものだけを許す。種類の引数は、一緒に指定される印（`SOCK_CLOEXEC`・`SOCK_NONBLOCK`）を除いてから比べる。フィルタは、補助のプロセス（sandbox helper）の CPU の種類の呼び出しの番号の表だけを許し、ほかの種類の呼び出し（x86_64 の上の i386 の互換の呼び出しと、x32 の番号）を拒む。理由（種類の比べ方と CPU の種類）: Rust の標準のライブラリは、ソケットの対を `SOCK_CLOEXEC` の印を付けて作るので、値の完全な一致で比べると拒んでしまう。x86_64 では、i386 の互換の呼び出し（`socketcall` など）は別の番号の表を使うので、それを拒まなければ `socket` の拒否を回り込める。理由（作れる種類を限ること）: seccomp は、`connect`・`sendto`・`sendmsg` の宛先（ポインタの先の構造体）を調べられないので、宛先では区別できない。接続していない Unix ドメインのデータグラムのソケットは、`connect` を呼ばずに `sendto` で宛先へ送れる（[unix(7)](https://man7.org/linux/man-pages/man7/unix.7.html)、[send(2)](https://man7.org/linux/man-pages/man2/send.2.html)）ので、`connect` を拒むだけでは足りない。そこで、作れるソケットを、外へ宛先を指定して送れない種類に限る。ソケットの対は、サンドボックスの中のプロセスの間の通知に使われることがあり、作った時点で互いに接続している。IP の通信を許した状態を含めて外部の Unix ドメインのソケットへの接続と未接続データグラムの宛先付き送信を拒み、処理系がこの規則の下で動くことは実機試験（`crates/benitoiteh/tests/sandbox_linux.rs`・`sandbox_macos.rs`・`sandbox_benitoite_run.rs`、処理系 `v0.0.7` は [P2 の結果](../../../plan/results/P2-safety.md)、`v0.0.12` は [macOS での確かめ](../../../plan/results/P5-47-macos-checks.md)）で確かめた。許した対のソケット（`socketpair`）から宛先付き送信で外部のソケットへ送れないことも、2026-11-16 に x86_64 の Linux 7.3.3（seccomp・Landlock・bubblewrap）および macOS 27.2.1（Seatbelt）の `tests/sandbox_linux.rs`・`tests/sandbox_macos.rs`（`crates/sandbox-probe` の `socketpair-send`・`socketpair-dgram`）で確かめた（Linux では `SOCK_DGRAM` の `socketpair` 生成自体が `EPERM` で拒まれ、`SOCK_STREAM` は `sendto` が失敗し、`SOCK_SEQPACKET` の `sendto` は宛先を無視して対の相手にだけ届き外部ソケットには届かない。macOS では `SOCK_STREAM` の `sendto` は対の相手にだけ届き、`SOCK_DGRAM` の `socketpair` からの外部 `connect`・`sendto` は `EPERM` で拒まれる）。Codex CLI の規則は Unix ドメインのソケットの接続を許すので、試作はそれより狭い。
- macOS では、ネットワークを使えないときは方針にネットワークの許可を書かない（Unix ドメインのソケットへの接続も拒まれる）。IP の通信を許すとき（`allow_ip = true`）も、Unix ドメインのソケットへの接続は名前解決のための `/private/var/run/mDNSResponder` だけを許し、`allow_loopback_port` のみの経路とオフライン経路では引き続き拒む。`com.apple.bsd.dirhelper` などのほかの Unix ソケットは拒んだままとする（実測で決定した）。
- 【方針】（2026-10-21、オーケストレータの決定）評価の example `skill_eval_judge` だけは、引数で指定した localhost の 1〜65535 のポートへの外向きの接続を許せる。`PolicyConfig.allow_loopback_port` の省略時は `None` とし、製品の経路は設定しない。待ち受け・ほかのポートと宛先・Unix ソケットを許さず、`allow_ip=true` で代用しない。Linux はこの例外の指定を拒む。理由: 既存の HTTP の評価の模擬通信を、通信を拒むほかの判定と同じ実行器で扱うためである。macOS の `localhost:PORT` の規則は、IPv4 の `127.0.0.1` と IPv6 の `::1` の同じポートへの外向きの通信を許し、TCP には限定しない（[評価の道具の記録](../../../../tools/skill-eval/SOURCE.md#p5-34-の全体の検査とレビューへの修正2026-10-21)）。なお、後述の TLS 検証用の `mach-lookup` 三種は、プロキシ経由の HTTPS でも必要になるため `allow_loopback_port` が指定された経路でも許す（実測で決定した）。
- 【決定】Linux では、`socket` で Unix ドメインのソケットを作れないので、サンドボックスの中のプロセスどうしが名前を付けた Unix ドメインのソケットで通信すること（テストのために立てるサーバ、言語の道具（tool）の IPC など）もできない。外部の Unix IPC（external Unix IPC） を要するコマンド（コンテナの道具（tool）、SSH のエージェントを使う git など）とあわせて、通常モード（normal mode）では `escalate` の承認を受けて、サンドボックスの外で動かす。Landlock ABI 9（`LANDLOCK_ACCESS_FS_RESOLVE_UNIX` と `LANDLOCK_SCOPE_ABSTRACT_UNIX_SOCKET`）が使えるカーネル（実測した Linux 7.3.3）では作業領域内どうしの通信を許して外を拒めることを C プログラムで確かめたが、カーネルの版（ABI 3 以降と ABI 9 以降）によってサンドボックス内で許されるシステムコールが変わる振る舞いの差を避けるため、当面はカーネル間で均一に seccomp による `socket(AF_UNIX)` 拒否を維持する（実測で決定した）。あわせて、既存の `socketpair` の例外では生成したソケットから外部のソケットへの `connect`・`sendto` が失敗すること（および Linux では `SOCK_DGRAM` の `socketpair` 生成自体が `EPERM` になること）を `sandbox-probe` で実測して確認した。この制限で通常モード（normal mode）の課題が失敗した数は、評価で分けて数える（[評価](../07-quality/07-02-evaluation.md)）。
- どの方針でも、seccomp で `ptrace`・`process_vm_readv`・`process_vm_writev`・`io_uring_setup`・`io_uring_enter`・`io_uring_register` を拒否する。理由: `io_uring` はソケットの呼び出しを経ずに通信でき、seccomp のネットワークの規則を回り込める。Codex CLI も同じ呼び出しを拒否する。
- macOS では、方針を `(deny default)` から始め、Mach のサービスの参照（`mach-lookup`）は、処理系とコマンドが動くのに要ると確かめたサービスだけを許す。理由: LaunchServices などのサービスに依頼すれば、サンドボックスの外でプログラムを起動させられる。macOS 実機での切り分け実測により、通信を許す経路（`allow_ip = true` または `allow_loopback_port` 指定時）に限って TLS・証明書検証のための三サービス（`com.apple.trustd`・`com.apple.trustd.agent`・`com.apple.TrustEvaluationAgent`）のみを許し、オフラインの経路では `mach-lookup` を一切許さない（実測で決定した）。`sysctl-read` も、要ると確かめた名前だけを許す。2026-10-17 に、Rust の標準のライブラリで書いたプログラムは、起動のときに `hw.pagesize_compat` を読めないと初期化で止まり、この名前だけを許せば起動できることを確かめた。
- 【決定】（2026-10-21 の実測・オーケストレータの決定に続き、2026-11-16 に実測と設計者の承認により `hw.ncpu` を追加した）macOS の共通の方針は、`hw.pagesize_compat` に加え、`hw.memsize`・`hw.pagesize`・`hw.ncpu` の四名の読み取りを `sysctl-name` で個別に許す。制限モード（restricted mode）・通常モード（normal mode）・判定の実行器はいずれも `PolicyConfig` から組み立てる共通の Seatbelt 方針で同じ四名の規則を使い、`sysctl-read` 全体や名前の接頭辞による許可は作らない。理由: 追加する三名は物理メモリの量・ページの大きさ・CPU コア数であり、秘密を含まず、標準の道具（tool）の起動と並列数の取得を壊さないために要る。オーケストレータが外の macOS で `sandbox-exec` と `/usr/bin/sort` を使って比較した結果、追加なし・各一名だけでは exit 2 と `sysconf pages: Operation not permitted` の警告になり、両方を許したときだけ exit 0・期待する並べ替えの出力・標準エラー空になった。`hw.ncpu` についても macOS 実機で、追加なしでは `available_parallelism` と `cargo build` が失敗し、`hw.ncpu` の追加のみで成功することを確かめた。
- 【決定】macOS のどのサンドボックスの方針（sandbox policy）でも、`(deny process-info*)` の後に `(allow process-info* (target self))` を置き、他のプロセスの情報を拒み、自分の情報だけを許す。理由: `sysctl(KERN_PROCARGS2)` は同じ利用者の別のプロセスの引数と環境を返しうる。親の `benitoiteh` や評価の Python の環境には、環境変数で指定した提供者（provider）のキーが含まれうるので、ファイルの読み取りの拒否と子の環境の整理だけでは足りない。2026-10-20 のレビューの実測（macOS 27.0.1）では、`deny default` と `deny sysctl-read` だけでは読め、この二文で拒否された。`KERN_PROCARGS2` の番号は macOS SDK の `sys/sysctl.h` による。自己の読み取りを正の対照にして、親と外の囮の環境の拒否を `tests/sandbox_macos.rs` と `tests/sandbox_skill_eval_judge.rs` で確かめる。
- macOS で守る名前を大文字と小文字を区別せずに比べるのは、macOS の既定のファイルシステムが区別しないので、`.GIT` を作れば git がそれを `.git` として使いうるからである。
- 2026-10-17 に、macOS 27.0.1 の Seatbelt が次のように働くことを、サンドボックスの外で本物の子プロセスで確かめた。読ませない場所を読めない。書ける場所（writable roots）の外と、守る場所（protected paths。まだないとき、付け替えて作るとき、`.GIT` の綴りを含む）に書けない。起動できるプログラムの一覧が子孫にも及び、書ける場所（writable roots）の下の実行ファイルは一覧にあっても起動できない。書ける場所（writable roots）の動的ライブラリを `DYLD_INSERT_LIBRARIES` で読み込ませられない。外部の Unix ドメインのソケットに、IP の通信を許す方針でも許さない方針でも、接続も宛先付きの送信もできない。IP の通信は方針のとおり。Seatbelt は記述子を閉じないので、close-on-exec の印のない記述子は子に残る（親は標準入出力のほかを渡さない）。ただし macOS では、Rust の標準のライブラリがパイプとソケットを作った後に印を付けるので、`benitoiteh` の別の糸が同時に作った記述子を、その間に起動した子が継ぎうる（2026-11-05 に再現した）。【決定】子の起動を一つの錠で一つずつにし、起動の中で作るパイプを別の起動の子に継がせない（[クレートの構成](../06-impl/06-01-crate-structure.md)の「lint と実装の規約」）。ソケット（提供者（provider）への接続、中継と秘密の入力の補助の受け付け）は起動の外で作るので、この錠では塞がらない。2026-11-05 のコードでは、ソケットを作る糸が子の起動と重なる流れはない。道具（tool）の実行と通信を重ねる変更や、`bash` を並行の道具（tool）にする変更をするときは、ソケットの作成も同じ錠で囲むかを改めて決める。

### .agents の守り

【決定】どの方針でも、守る名前に `.git` と `.benitoiteh` に加えて `.agents` を含める。サンドボックスの中のプロセスは、`.git` と同じく、書ける場所（writable roots）の根の直下の `.agents` には、あってもなくても書けず、それより深いところにすでにある `.agents` にも書けない（前述の「Linux のファイルシステムの見え方」。macOS はどの深さでも守る）。Linux では、まだない入れ子の `.agents` をサンドボックスの中から作れる。作られた置き場所の Skill などは、信頼を受けた置き場所の一覧にないので、後の起動で尋ね直すまで読まない（[セキュリティモデル](03-01-security-model.md)の「プロジェクトの信頼」の「置き場所が増えたとき」）。macOS でも Linux と同じく、書ける場所（writable roots）の中の守る名前（根の直下と 3 段までの深さ）がシンボリックリンクなら、サンドボックスを掛けずに失敗とする。理由: Seatbelt の守りはリンクを解いた後のパスに名前を当てるので、`.agents -> tools/agents` のようなリンクの先を守らない（2026-11-04 に macOS の実機で、このリンクを通して書けることを確かめた）。代わりに、守る名前をリンクにしたプロジェクト（`.agents` を別の場所の Skill の置き場所へのリンクにしたものなど）では、サンドボックスの中のコマンドがどれも起動しない。安全の性質を弱めないため、この代償を受け入れる。失敗の文は、守る場所（protected paths）が書ける場所（writable roots）の中のリンクを通ることを示す。利用者は、リンクを実のディレクトリに置き換えるか、`danger-full-access` を選ぶ（2026-11-05 に設計者が決めた）。プロジェクトを作る道具（tool。`create_project`）は、作る先のパスに守る名前（`.agents` を含む）があれば拒む。理由: `.agents` の下にプロジェクトを作ると、書ける場所（writable roots）の根が `.agents` の中になり、以後の書き込みが `.agents` の確認を受けない。

【決定】macOS でも、書ける場所（writable roots）の根の `.git` が別の場所を指すファイル（`gitdir:` の行）であれば、起動のときに指す先の実のパスを求め、書ける場所（writable roots）の中にあれば、その下への書き込みを Seatbelt の規則で拒む（2026-11-05 に設計者が決めた）。書ける場所（writable roots）の中の要素の経路にシンボリックリンクがあれば起動を止め、根と指す先の間の祖先を付け替えられないようにする（Linux の `check_links`・`pin_ancestors` と同じ趣旨）。全要素を見ないのは、`/var`・`/tmp` を通る絶対の `gitdir:` で起動を止めないためである。行の読み方は Linux と同じとし、行が不正なら起動しない。入れ子の `.git` ファイルと `commondir` は、Linux と同じく辿らない。理由: Seatbelt の規則は `.git` という名前を守るので、`gitdir: metadata` のように別の名前のディレクトリを指すと、その下の hooks と設定に書けてしまう。Linux はこの指す先を読み取りだけで重ねて守っていた（前述の「Linux のファイルシステムの見え方」）。

例外として、制限モード（restricted mode）で、利用者が `write_agents` を付けた一回の実行を確認したときは、その一回の方針だけ守る名前から `.agents` を外す（[道具](../01-agent/01-03-tools.md)の「benitoite_run（制限モード）」、[利用者の確認](03-03-approval.md)の「.agents への書き込み」）。外すのは、報告のエフェクトに `File.Write` があってプロジェクトが書ける場所（writable roots）に入るときだけとする。`.git` と `.benitoiteh` は外さない。`danger-full-access` では、`bash` は方針のとおり確認なしに `.agents` を書ける。`write`・`edit` は、このモードでも `.agents` の下に書くときは一回ごとに確認する（非対話（non-interactive）の `exec` では `--allow-agents-write` が無ければ拒む）。それ以外の通常モード（normal mode）の `bash` では、`.agents` に書くコマンドは `escalate` の承認を受けて外で動かす。

理由: `.agents` のスキルと設定（`.agents/skills`、ほかのエージェントハーネス（agent harness）が読む `hooks.json` など）は、次のセッションと、ほかのハーネス（harness）が読み込み、スクリプトを含むこともある。サンドボックスの中のコマンドが利用者の知らないうちに書き換えると、プロンプトインジェクションや、ほかのハーネス（harness）で動くプログラムを残せる。Benitoite のスクリプトでスキルを作ることは試作の目的の一つなので、守ったうえで、利用者が一回ごとに許せるようにする。2026-11-02 に設計者が決めた（守る範囲を `.agents` の全体とすること、引数で求めて一回ごとに確認すること、非対話（non-interactive）では `--allow-agents-write` で許すこと）。

### 読ませないホームの場所

【決定】どの方針でも、ホームの下の次の場所を読ませない場所の候補とする。候補のうち、方針を作るときにないものは飛ばし、シンボリックリンクは指す先を塞ぐ。OS ごとに分けず、両方の OS の場所を候補にする。

| 組 | 場所（`~` はホーム） |
|---|---|
| 資格情報 | `~/.ssh`・`~/.gnupg`・`~/.aws`・`~/.azure`・`~/.config/gcloud`・`~/.gcloud`・`~/.kube`・`~/.docker`・`~/.git-credentials`・`~/.netrc`・`~/.npmrc`・`~/.bunfig.toml`・`~/.config/bun/bunfig.toml`・`~/.vault-token`・`~/.credentials`・`~/.secrets`・`~/.keys`・`~/.pki`・`~/.terraform.d`・`~/.config/op`・`~/.env`・`~/.envrc` |
| パスワードの保管庫 | `~/.password-store`・`~/.1password`・`~/.op`・`~/.local/share/keyrings`・`~/Library/Keychains`・`~/Library/Group Containers/2BUA8C4S2C.com.1password`・`~/Library/Application Support/1Password`・`~/Library/Containers/com.1password.1password` |
| シェルの履歴 | `~/.bash_history`・`~/.zsh_history`・`~/.history`・`~/.python_history` |
| シェルの起動の設定 | `~/.bashrc`・`~/.bash_profile`・`~/.bash_login`・`~/.bash_logout`・`~/.profile`・`~/.zshrc`・`~/.zprofile`・`~/.zlogin`・`~/.zlogout`・`~/.config/fish` |
| 道具（tool）の資格情報のファイル | `~/.cargo/credentials.toml`・`~/.cargo/credentials`・`~/.pypirc`・`~/.gem/credentials`・`~/.config/git/credentials`・`~/.config/gh/hosts.yml`・`~/.codex/auth.json`・`~/.claude/.credentials.json`・`~/.gemini/oauth_creds.json` |
| ブラウザのプロファイル | `~/.config/google-chrome`・`~/.config/chromium`・`~/.mozilla/firefox`・`~/.config/microsoft-edge`・`~/.config/BraveSoftware`・`~/.config/vivaldi`・`~/.config/opera`、macOS の `~/Library/Application Support` の下の Chrome・Chromium・Firefox・Microsoft Edge・Arc・BraveSoftware・Vivaldi・Opera のディレクトリ、`~/Library/Safari`・`~/Library/Cookies` |

理由: 通常モード（normal mode）の `bash` と、`File.Read` を確認したスクリプトは、読める場所の秘密を出力に含めて LLM の提供者（provider）へ送れる。組は nono の既定の拒否の組（<https://github.com/nolabs-ai/nono> のコミット `c657265f65457efbd0b4e9e2cf246bdeb45cbe22` の `crates/nono-cli/data/policy.json` の `deny_credentials`・`deny_keychains_macos`・`deny_keychains_linux`・`deny_shell_history`・`deny_browser_data_macos`・`deny_browser_data_linux` と、`deny_macos_private` の `~/Library/Cookies`）から採った。nono の `deny_shell_configs` からは、`~/.zshenv` だけを採らなかった。理由: zsh は、対話でない起動（`zsh -c`）でも `~/.zshenv` を読むので、読めないと、zsh のスクリプトを使う道具（tool）が、そこで設定した `PATH` を失う。macOS では zsh が既定のシェルである。`~/.zshenv` に書いた秘密は読めるままになる。ほかの起動の設定は、`export` した秘密を含みやすいので読ませない。`benitoiteh` の `bash` は `bash -c` で起動するので、起動の設定を読まない。子のコマンドが `bash -l` や `bash -i` を起動すると、読めない設定について警告を出して続け、その設定の `PATH` などは効かない（2026-11-02 に、Alpine 3.22.7 の bash で、root でない利用者で確かめた）。2026-11-02 に設計者が決めた。

道具（tool）の資格情報のファイルの組は、2026-11-05 に、道具（tool）が資格情報（トークン、パスワード、API キー）を平文のファイルに置くことを一次資料で確かめたものだけを、設計者の指示で加えた。資格情報のほかの設定を持つディレクトリ（`~/.cargo`・`~/.config/gh`・`~/.codex` など）は塞がず、資格情報のファイルだけを塞ぐ。確かめた資料は次のとおりである。

- Cargo は、`cargo login` で得たレジストリのトークンを `$CARGO_HOME/credentials.toml`（古い名前は拡張子のない `credentials`）に TOML の文字列で置く。`CARGO_HOME` の既定は `~/.cargo` である（<https://doc.rust-lang.org/cargo/reference/config.html> の「Credentials」）。
- `~/.pypirc` は、パッケージの登録先のパスワードか API のトークンを平文で持つ（<https://packaging.python.org/en/latest/specifications/pypirc/>）。
- RubyGems は、サインインの後に API のキーを `~/.gem/credentials` に置く（<https://guides.rubygems.org/publishing/>）。
- git の `credential-store` は、利用者が選んだときに、資格情報を平文で `~/.git-credentials` か `$XDG_CONFIG_HOME/git/credentials`（既定は `~/.config/git/credentials`）に置く（<https://git-scm.com/docs/git-credential-store>）。
- GitHub CLI は、トークンを OS の資格情報の保管庫に置き、保管庫がないか使えないときと `--insecure-storage` のときに、設定のディレクトリの `hosts.yml` に平文で置く（<https://cli.github.com/manual/gh_auth_login>、<https://github.com/cli/cli> のコミット `eeb44bc432c0107de002dadd34a61b4e2bd15882` の `internal/config/config.go`、<https://github.com/cli/go-gh> のコミット `4e83b33c301de3d1d4d30df34db06648f898c389` の `pkg/config/config.go`）。保管庫を使う環境では、このファイルにトークンはない。それでも加えるのは、保管庫のない Linux の機械ではトークンがここに置かれ、ほかに秘密を持たないからである。
- Codex CLI は、既定でログインの情報（API のキーとトークン）を `$CODEX_HOME/auth.json` の JSON に置く。`CODEX_HOME` の既定は `~/.codex` である（<https://github.com/openai/codex> のコミット `48524f337a84b570f0c2453ca43ec9a1a29375c0` の `codex-rs/login/src/auth/storage.rs`・`codex-rs/config/src/types.rs`・`codex-rs/utils/home-dir/src/lib.rs`）。
- Claude Code は、Linux でログインの情報を `~/.claude/.credentials.json` に置く。macOS はキーチェーンに置き、使えないときに同じファイルに置く（<https://code.claude.com/docs/en/iam>）。
- Gemini CLI は、Google のログインの資格情報を `~/.gemini/oauth_creds.json` の JSON に置く（<https://github.com/google-gemini/gemini-cli> のコミット `89e9d25d67e7dc7cb0deb84ad2c3474b7a392d31` の `packages/core/src/config/storage.ts`・`packages/core/src/code_assist/oauth2.ts`・`packages/core/src/utils/paths.ts`）。

秘密を含むことがあるが、いつも含むとは限らない場所（Maven の `~/.m2/settings.xml` など）は加えない。理由: 読ませないと、秘密を持たない利用者の道具（tool）まで、サンドボックスの中で設定を読めなくなる。サンドボックスの中の `gh` と `cargo publish` などは、保存した資格情報を読めないので認証なしで動くか失敗する。認証が要るときは、環境の規則（environment rules）で通したトークン（`GH_TOKEN` など）を使うか、`escalate` で外で動かす。

読めない設定のファイルの扱いはプログラムによる。2026-11-02 に、読めない `~/.npmrc` があっても npm 10.9.9 の `npm config get registry` が通ること、Python の標準の `netrc.netrc()` は読めない `~/.netrc` で `PermissionError` を投げることを確かめた。読ませない場所に頼るプログラム（`kubectl`・`docker` の認証、`gcloud` など）は、サンドボックスの中では認証に失敗するので、`escalate` で外で動かす。

macOS で `~/Library/Keychains` を読ませないことの影響を、2026-11-04 に、その場所だけを読ませない Seatbelt の方針で確かめた。`curl`、`git`（HTTPS）、`/usr/bin/python3` の `urllib`、`nscurl`（Security.framework）の TLS の検証は、読ませない場合も通った。読めなくなるのは利用者の login のキーチェーンで、`security default-keychain` は既定のキーチェーンを見つけられず、`git` の `osxkeychain` などの資格情報の補助は使えない。これは読ませない目的のとおりである。利用者が login のキーチェーンに加えた独自のルート証明書を、サンドボックスの中の検証が使えるかは確かめていない。評価の判定の例（`examples/skill_eval_judge.rs`）は、すでに `~/Library/Keychains` を読ませない場所に入れている。

プロジェクトの中の `.env` などは、制限モード（restricted mode）でだけ読ませない（後述の「制限モードの方針」）。通常モード（normal mode）の `bash` からは読める（[道具](../01-agent/01-03-tools.md)の「読まないファイル」）。

### 書ける場所の検査

【決定】起動のときと `create_project` のときに、書ける場所（writable roots。プロジェクトのディレクトリ（project directory）、セッションの一時ディレクトリ（session temp directory）、通常モード（normal mode）で設定で足した場所）を実のパスで調べ、次のどれかに当たれば誤りとして止める（`create_project` では作らない）。

- 書ける場所（writable roots）が、ファイルシステムの根か、利用者のホームディレクトリか、それらを含むディレクトリである。
- 書ける場所（writable roots）が、ホームディレクトリの直下の名前が `.` で始まるディレクトリ（`~/.config`・`~/.local` など）か、macOS の `~/Library` 自身か、その中にある。理由: これらの下には、利用者のログインのとき、端末を開いたとき、ほかのプログラムが起動するときに読まれる設定と実行ファイルの置き場所（`~/Library/LaunchAgents`・`~/.config/autostart`・`~/.local/bin` など）が多い。
- 書ける場所（writable roots）が、`benitoiteh` の設定のディレクトリかデータのディレクトリ（[CLI と設定ファイル](../05-interface/05-01-cli.md)の「データの置き場所」）と重なる（どちらかが他方を含むか、同じである）。
- プロジェクトのディレクトリ（project directory）と一時ディレクトリ（session temp directory）が重なる。
- 【決定】通常モード（normal mode）で設定で足した書ける場所（writable roots。`normal.writable_roots`）が、一時ディレクトリ（session temp directory）を置く根（`TMPDIR`、なければ `/tmp`。実のパスで比べる）か、その祖先である（2026-10-20 に設計者が決めた）。根の下の場所（`/tmp/build` など）は足せる。この誤りは `doctor` も示す。理由: 子プロセスが根そのものに書けると、同じ根に置くほかのセッションの一時ディレクトリ（session temp directory。一時的なスクリプト（scratch script）を置く）を書き換えられる。根か祖先に書けると、根をシンボリックリンクに差し替えて、`benitoiteh` が根のパスを辿って行う一時ディレクトリ（session temp directory）の削除と掃除（[セッション](../01-agent/01-05-sessions.md)の「一時ディレクトリ」）を、根の外へ向けられる。`TMPDIR` を設定していない Linux で `/tmp` を足していた設定は、起動できなくなるので、`/tmp` の下の場所を足す形に改める。
- 【決定】`create_project` では、作るディレクトリの実のパスのどれかの要素が `.git` か `.benitoiteh`（大文字と小文字を区別しない）である。理由: `.git` の中をプロジェクトにすると、守る名前の判定に掛からずに `hooks/` を書け、利用者が後で親のディレクトリで git を使うと、書いたプログラムがサンドボックスの外で動く（2026-10-18 の下調べで見つかった）。
- 書ける場所（writable roots）が、`benitoiteh` の実行ファイル（実のパス）を含む。理由: 子プロセスが実行ファイルを書き換えると、利用者が次に起動したときに、書き換えたプログラムがサンドボックスの外で動く。Linux では、補助のプロセス（sandbox helper）として起動した書き換えたプログラムが、Landlock と seccomp を掛けずに目的のプログラムを動かせる（2026-10-17 の点検で見つかった）。

理由: ホームディレクトリを書ける場所（writable roots）にすると、`File.Write` を確認したスクリプトが、シェルの起動のファイル（`~/.zshrc` など）や `benitoiteh` の設定（許すプログラムの一覧）を書き換えられる。利用者が後で端末を開いたときや次に起動したときに、そのプログラムはサンドボックスの外で動く。`.git` を守るのと同じ危険である。設定とデータのディレクトリが書ける場所（writable roots）に入ると、子プロセスが、セッションの記録、巻き戻し（rewind）の記録、切り詰めた出力の置き場所を書き換えられる。一時ディレクトリ（session temp directory）がプロジェクトの中にあると、`File.Write` を確認していないスクリプトが、一時ディレクトリ（session temp directory）を通してプロジェクトに書ける。

### 制限モードの方針

【決定】制限モード（restricted mode）で処理系を起動するときの方針は次のとおりとする。表の「エフェクト」は、確認の直前に得た処理系の検査の報告のエフェクト（`main` の宣言の上限。テストでは選んだテストの関数の和）であり、処理系に `--allow-effects` で渡す集合と同じである（[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「実行の前の検査の報告」）。

| 要素 | 値 |
|---|---|
| 読める範囲 | 既定から、プロジェクトの中の秘密を含みやすい名前（後述）を除いたもの |
| 書ける場所（writable roots） | エフェクトに `File.Write` を含むときは、プロジェクトのディレクトリ（project directory）と一時ディレクトリ（session temp directory）。含まないときは一時ディレクトリ（session temp directory）だけ |
| ネットワーク（IP の通信） | エフェクトに `Http.Listen` を含むときは、利用者が確認したときだけ IP のすべてを使える。`Http.Connect` だけを含むときは、利用者が確認したときだけ `benitoiteh` の中継を通せる（名指しの原子が覆う宛先は尋ねずに通す。それ以外の IP と名前の扱いは後述の「通信の中継」）。両方を含むときは IP のすべてを使い、`Http.Connect` の宛先は限られない。どちらも含まないときは使えない |
| 起動できるプログラム | エフェクトに `Process.Run` を含むときは、処理系の実のパスと、制限モード（restricted mode）で実行を許すプログラム（後述）。含まないときは、処理系の実のパスだけ |
| 書ける場所（writable roots）のファイルの実行 | 拒否する。macOS では、書ける場所（writable roots）の下のファイルを実行できる形でメモリに写すこと（`file-map-executable`）も拒否する |
| 置き換える一つのファイル | `benitoite_package_update` の下見では、プロジェクトの根の `package.bnt`（ほかの起動では指定しない） |

- 処理系に渡す `--work` はプロジェクトの実のパス、`--tmp` は実行ごとにセッションの一時ディレクトリ（session temp directory）の下へ作ったディレクトリの実のパスである（[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「処理系の起動」）。`{tmp}` はこの実行ごとのディレクトリ、`{work}` はプロジェクトを指す。どちらも、OS のサンドボックス（OS sandbox）がもともと許す場所（一時ディレクトリ（session temp directory）と、`File.Write` を含むときのプロジェクト）の外へ書き込みを広げない。`--secrets` は渡さないので、`{secrets}` を要するスクリプトは R0302 で実行の前に止まる。理由: 基点の登録は、処理系の範囲の判定に使う名前を与えるだけで、OS のサンドボックス（OS sandbox）の方針を広げない。実行ごとのディレクトリをセッションの一時ディレクトリ（session temp directory）の下に作るのは、その場所がどの実行でも書ける唯一の場所だからである。
- 書ける場所（writable roots）のファイルの実行を拒むのは、スクリプトが `File.Write` で書いたライブラリを、`Process.Run` の環境変数（`DYLD_INSERT_LIBRARIES`・`LD_PRELOAD`）で処理系や許したプログラムに読み込ませ、Benitoite の外のコードを動かす道を塞ぐためである。Benitoite の `Process` のモジュールは、起動するコマンドに環境変数を渡せる。処理系（`v0.0.7`）は、`Command.environment` に `DYLD_`・`LD_` で始まる名前を明示することを拒むが、親から受け継いだ環境変数と、許したコマンドが子に設定する変数は対象の外であり、この拒否はサンドボックスの代わりにならない（[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「処理系への要望」）。Linux では、処理系と許したプログラムを静的リンクに限る（後述）ので、`LD_PRELOAD` は効かない。
- `Log` は一時的なスクリプト（scratch script）の確認なしの既定に含めるが、書ける場所（writable roots）、IP の通信、起動できるプログラムを広げない。確認なしの実行では、読める範囲も狭く限る（[利用者の確認](03-03-approval.md)の「一時的なスクリプト」）。既定の標準エラー出力は子プロセスの出力として受け、利用者が定義した受け手に残る `File.Write` などはそのエフェクトの規則を別に適用する（[Benitoite のリファレンス](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/reference/benitoite.md)の「Structured logging and source locations」「File and JSON log sinks」）。
- 利用者のスクリプトを実行しない処理系の起動（`benitoite_check` と書いた後の検査（check after write）、実行の前の検査、版と Skill の文書の問い合わせ）は、書ける場所（writable roots）を一時ディレクトリ（session temp directory）だけ、ネットワークを使えない方針で行う。`benitoite_package_update` の下見はこれに加え、置き換える一つのファイルに根の `package.bnt` を指定する。macOS では、処理系が `package.bnt` を書き換えてからハーネス（harness）が元に戻すまでの短い間、確認していない記録がファイルにある（[セキュリティモデル](03-01-security-model.md)の「保証しないこと」）。Linux では、根を段の場所 S に重ねてその写しに書き、本物の `package.bnt` は変えない。S は下見の終わりに消し、消せなければそのことを結果に書く。
- 【決定】制限モード（restricted mode）では、どの起動でも（問い合わせ、実行、テスト、一時的なスクリプト（scratch script））、プロジェクトの中の、道具（tool）が読まない名前（[道具](../01-agent/01-03-tools.md)の「読まないファイル」の `.env`・`.env.*`（例と見本を除く）、鍵と証明書の形の名前、`.ssh`・`.gnupg`・`.aws`・`.netrc`・`.git-credentials`）のファイルとディレクトリを、読ませない場所に加える。探す深さは、入れ子の守る場所（protected paths）と同じく根から 3 段（`a/b/.env` まで）とし、`.git` は辿らない。名前がシンボリックリンクであれば、指す先を塞ぐ。通常のファイルとディレクトリでない先は塞がない。リンクの先がプロジェクトか一時の場所と同じか、その祖先であれば（`.ssh -> ..` など）、塞ぐと何も読めずに動かないので、起動を止め、失敗の文でそのリンクを示す。権限がなくて一覧を読めないディレクトリは、探さずに飛ばす。理由: 同じ利用者で動く子も、そのディレクトリを読めない。処理系にはファイルの権限を変える手段がない。利用者が設定で許したほかのプログラムが権限を変えうることは、「許したプログラムが内蔵する解釈系」と同じく、許したプログラムの限界とする（[セキュリティモデル](03-01-security-model.md)の「保証しないこと」）。Benitoite のソース（`.env.bnt` など、拡張子が `.bnt` のもの）は塞がない。理由: 処理系は検査と実行にソースを読む。このようなソースは、取り込みの確認（[利用者の確認](03-03-approval.md)の「制限モードの確認」）と、位置がそのファイルである診断を件数だけ示す規則（[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「終了状態と診断の受け渡し」）で扱う。塞ぐと、読めないという診断にそのパスが載り、テストも動かなくなる。利用者が `read.exclude` で足した規則は、まだ加えない。理由: `File.Read` を確認したスクリプトと、確認なしの範囲（auto-run effects）に `File.Read` を足した一時的なスクリプト（scratch script）は、プロジェクトの `.env` を読んで出力に含め、LLM の提供者（provider）へ送れた。制限モード（restricted mode）の保証を、道具（tool）の規則と揃える。macOS の Seatbelt は名前の正規表現でどの深さも拒めるが、macOS で確かめられないうちは、Linux と同じく探す形にする。代わりに、`.env` を読む正当なスクリプトは制限モード（restricted mode）では動かず、塞いだファイルには書けない。子プロセスが動いている間に作られたファイルと、4 段より深いファイルは塞がない。2026-11-02 に設計者が、通常モード（normal mode）の `bash` は塞がず、制限モード（restricted mode）だけを塞ぐと決めた。
- 【決定】macOS では、上の探す仕組みに加えて、プロジェクトの下のどの深さでも、最後の要素が秘密の名前（上と同じ名前。`.git` を除く）のファイルとディレクトリを、Seatbelt の正規表現の規則で読ませない。例外（`.env.example`・`.env.sample` と、拡張子が `.bnt` のもの）は、拒む規則の中に `require-not` で組み込み、許す規則を後から足さない。秘密の名前のディレクトリの下は、例外の名前でも読ませない（`.ssh/x.bnt` など）。2026-11-04 に設計者が決めた。理由: 探す仕組みは 3 段までしか塞がず、起動の後に作られたものも塞がないが、`services/api/config/.env` のような 4 段より深い `.env` は珍しくない。許す規則を後に置くと、読める範囲（`ReadAccess::Roots`）の外まで読めるようにしうる。探す仕組みは、秘密の名前のリンクの先（解いた後のパスは規則に合わない）を塞ぐために残す。Linux の bubblewrap と Landlock は名前の形で拒めないので、Linux は探す仕組みだけで守り、4 段より深いものと起動の後に作られたものは保証の外とする。macOS の規則は、`.env.example` という名前のディレクトリの下も読ませないので、探す仕組みより少し広く塞ぐ。
- エフェクトに応じて方針を狭めるのは、Benitoite の静的検査（エフェクトにない組み込みの操作を行わない）と OS のサンドボックス（OS sandbox）を重ねるためである。静的検査が正しければ、狭めた方針はスクリプトの動作を妨げない。処理系に欠陥があっても、確認していない種類の操作は OS のサンドボックス（OS sandbox）が拒否する。検査と実行の間にスクリプトが変えられ、確認していないエフェクトを持つスクリプトが動いたときも、書き込み・ネットワーク・プログラムの起動は、確認したエフェクトから作った方針の範囲にとどまる（[セキュリティモデル](03-01-security-model.md)の「保証しないこと」）。

### 制限モードで実行を許すプログラム

【決定】制限モード（restricted mode）の子プロセスが起動できるのは、処理系の実のパスと、利用者の設定ファイルの `restricted.allowed_programs` に絶対パスで書いたプログラムだけである。

- 許すプログラムは、OS の実行ファイルの形式（Mach-O か ELF）のファイルであり、`#!` で始まるスクリプトでなく、書ける場所（writable roots。現セッションのプロジェクト・一時領域・追加の書ける場所（writable roots）に加え、モードによらず `normal.writable_roots` を含む。祖先ディレクトリの `(dev, ino)` 一致でも拒む）の外にあるものに限る。Linux では、さらに静的リンク（後述）に限る。処理系自身にも同じ規則を当てる（[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「処理系の見つけ方と版の確かめ」）。理由: 書ける場所（writable roots）の中のプログラムを許すと、スクリプトや通常モード（normal mode）の操作がその中身を解釈系の写しで上書きできる。
- 設定に、別の言語の処理系か、別のプログラムを起動するための道具（tool）を書いたら、`benitoiteh` は起動のときに誤りとして止まる。判定は、シンボリックリンクを解いた実のパスのファイルの名前で行う。名前の一覧は、`sh`・`bash`・`zsh`・`dash`・`ksh`・`csh`・`tcsh`・`fish`・`busybox`・`toybox`・`python*`・`perl*`・`ruby*`・`node`・`deno`・`bun`・`lua*`・`luajit`・`php*`・`Rscript`・`julia`・`osascript`・`awk`・`gawk`・`mawk`・`nawk`・`tclsh*`・`wish*`・`expect*`・`vi`・`vim*`・`nvim`・`emacs*`・`gdb`・`lldb*`・`ksh*`・`bsd-csh`・`nodejs`・`env`・`xargs`・`nohup`・`sudo`・`doas`・`open`・`launchctl`・`systemd-run`・`docker`・`podman`・`tmux`・`screen`・`ssh` と、Linux の動的リンクのローダ（`ld-linux*`・`ld-musl*`）である。一覧は、Codex CLI が永続化を拒む解釈系と起動の道具（tool）の一覧（`BANNED_PREFIX_SUGGESTIONS`）を元に、シェルを内蔵するもの（`busybox`）、解釈系を内蔵するもの（`vim`・`gdb`）、ほかの仕組みにプロセスを起動させるもの（`open`・`systemd-run`・`docker`・`tmux`・`ssh`）を加えた（[先行事例](../08-appendix/08-01-prior-art.md)）。`*` は前方一致を表す。版の付いた実の名前（macOS の `/usr/bin/tclsh` の実のパスは `tclsh8.5`、`/usr/bin/wish` は `wish8.5`。2026-10-18 に macOS 27.0.1 で確かめた）と、Linux の alternatives の実の名前（`vim.basic`・`emacs-nox`・`ksh93` など）を当てるためである。
- 一覧は名前による判定であり、名前を変えた解釈系の写しと、一覧にない、解釈系を内蔵したプログラムは防げない（[セキュリティモデル](03-01-security-model.md)の「保証しないこと」）。利用者が許すプログラムを選ぶときは、そのプログラムが解釈系を持たないことと、プロセスグループを抜けて常駐するプロセスを作らないことを、利用者が確かめる。設定の説明の文書にそう書く。
- 許したプログラムが内部で別のプログラムを起動しようとしても、その別のプログラムが一覧になければ OS のサンドボックス（OS sandbox）が拒否する（前提に挙げた macOS での確かめのとおり、許可は子孫に及ぶ）。hooks などで `sh` を起動するプログラムを許しても、`sh` は起動できない。

【決定】Linux で処理系か許したプログラムが動的にリンクされているときは、制限モード（restricted mode）を起動しない。理由: 動的リンクの実行ファイルを起動するには、ローダ（`ld-linux` など）の実行を許す必要がある。ローダは引数に渡した任意の実行ファイルを読み込んで動かせるので、ローダを許すと、Python などの解釈系を、その実行ファイルの実行の権利なしに動かせてしまう。静的リンクのプログラムならローダを許す必要がない。静的にリンクされているかは、ELF のヘッダの並びに `PT_INTERP` がないことで判定する。この判断は、Landlock の実際の振る舞いと合う（前述の「サンドボックスの掛け方」）。多くの Linux の配布物のコマンド（`sort` など）は動的にリンクされているので、Linux の制限モード（restricted mode）で許せるプログラムは実際には限られる。

### 通常モードの方針

【決定】通常モード（normal mode）の方針は、利用者が次の三つから選ぶ。名前と意味は Codex CLI の方針に揃える。

| 方針 | 読める範囲 | 書ける場所（writable roots） | ネットワーク | 起動できるプログラム |
|---|---|---|---|---|
| `read-only` | 既定 | 一時ディレクトリ（session temp directory）だけ | 使えない | 制限しない |
| `workspace-write`（既定） | 既定 | プロジェクトのディレクトリ（project directory）と一時ディレクトリ（session temp directory。と設定で足した場所） | 使えない（設定で使えるようにできる） | 制限しない |
| `danger-full-access` | 制限しない | 制限しない | 使える | 制限しない（サンドボックスを掛けない） |

- `danger-full-access` は、起動のときのオプションか利用者の設定でだけ選べる。プロジェクトの設定では選べない。
- 承認を受けてサンドボックスの外で動かすコマンド（`bash` の `escalate`）は、その一回だけ `danger-full-access` で動かす。
- 【決定】`escalate` で外で動かす一回の `PATH` からは、選んだ方針の書ける場所（writable roots）に届く項目を除く。項目を根から一段ずつ辿り、通るディレクトリが書ける場所（writable roots）の中にあるか、書ける場所（writable roots）の根と同じもの（デバイスと inode が一致する）であるか、途中のシンボリックリンクが書ける場所（writable roots）の中にあれば届くとみなす。リンクは指す先も同じに辿る。相対の項目（空の項目を含む）は作業ディレクトリに依るので除く。調べられない項目も除く。サンドボックスの中で動かすコマンドの `PATH` は変えない。理由: 中のコマンドは、`PATH` にある書ける場所（writable roots。プロジェクトの `node_modules/.bin` など）に偽の `git` を置ける。利用者が `git push` の外での実行を承認すると、承認の画面に出ない偽のプログラムが外で動く。nono も、外で動かす補助の `PATH` から書ける場所（writable roots）を、リンクの各段まで調べて除く（<https://github.com/nolabs-ai/nono> のコミット `c657265f65457efbd0b4e9e2cf246bdeb45cbe22` の `crates/nono/src/broker_path.rs`）。デバイスと inode で比べるのは、大小文字を区別しないファイルシステムの綴りの違いや、別の場所の bind マウントから根に入る道を捕まえるためである（macOS では確かめていない）。秘密の入力の仲介の補助（`SSH_ASKPASS` など）は、書ける場所（writable roots）の外に置いた `benitoiteh` の実行ファイルへの絶対のパスで指すので、`PATH` に依らない（[秘密の入力](03-04-secrets.md)の「段 2: `benitoiteh` が秘密の入力を仲介する」）。【決定】`PATH` のほかの、プログラムとライブラリの探し方を変える変数（`GIT_EXEC_PATH`・`PYTHONPATH`・`NODE_PATH`・`LD_LIBRARY_PATH`・`DYLD_*` など）は、書ける場所（writable roots）に届く項目を除かず、変数も除かない（2026-11-05 に設計者が決めた）。理由: 承認したコマンドがプロジェクトのコード（テストやビルドの手順）を動かすなら、変数によらず、書ける場所（writable roots）に置かれたコードが外で動く。変数の項目を除いても、この道は塞がらない。`PATH` を扱うのは、`git push` のようにプロジェクトのコードを動かさないコマンドでも、`PATH` の書ける場所（writable roots）に置いた同じ名前の偽のプログラムが代わりに動くからである。利用者がこれらの変数を子に渡したくなければ、環境の規則（environment rules）で除ける（後述の「環境の規則」）。

### 通信の中継

【決定】通常モード（normal mode）の `[normal] network = "proxy"` では、サンドボックスの中のコマンドの通信を、`benitoiteh` の中の HTTP のプロキシ（中継）にだけ通し、許したドメインにだけ届ける。`workspace-write` の方針でだけ効き、`read-only` では今までどおり通信させない。2026-11-02 に設計者が、次の形を決めた。

- **許すドメイン**: 利用者の設定の `[normal] allowed_domains` にある名前（`web_fetch` と同じ規則で正規化した完全一致）、このセッションで許した名前、このコマンドで許した名前を、確認なしに通す。ほかの名前は、対話の起動（および ACP の起動）で、承認の方針（approval policy）が尋ねることを許すとき（`never` でないとき）に、コマンドの実行の途中で利用者に尋ねる。答えは `[y]` このコマンドだけ許す、`[s]` このセッションの間このドメインを許す、`[n]` 断る、の三つとする。同じドメインへの接続が重なっても、確認は一度だけ出す。同じコマンドの中で断ったドメインは、再試行でも尋ね直さずに断る。コマンドが終わったら（取り消しと時間切れを含む）、答えを待っていた接続も断り、後から届いた答えはどの許可にも加えない。コマンドの終了の状態と、確認の応答の採用・セッションとコマンドの許可の更新は同じ錠で直列化し、終了と応答が重なっても終わったコマンドの確認からセッションの許可が増えないようにする。答えを待つ接続は、セッションの全体で 16 までとし、超えた分は尋ねずに断る。理由: 終わったコマンドの古い確認に `[s]` と答えて、そのドメインをセッションに許すことと、答えを待つ接続を溜めて主のプロセスの糸と記述子を枯らすことを防ぐ。非対話（non-interactive）の起動（`exec`）では尋ねず、一覧にないものを断る。許可はドメインのすべてのポートに効く（[確認](03-03-approval.md)の「通信の確認」）。
- **宛先のアドレス**: 名前は一度だけ解決し、解決したアドレスに一つでも私的なもの・特殊用途のものがあれば、どのアドレスにもつながない。判定は `web_fetch` と同じ（[道具](../01-agent/01-03-tools.md)の「web_fetch」）であり、ループバック、リンクローカル（クラウドのメタデータを含む）、私的な範囲、マルチキャストなどと、機械自身の口に付いたアドレス（そのアドレスで bind できるもの。Mac の大域の IPv6、VPS の公開の IPv4 など）を拒む。IP アドレスで指した宛先も断る。理由: 許したドメインの名前を手元や社内のアドレスへ向けて、サンドボックスの外のサービスに届かせることを防ぐ。ルータの公開のアドレスへの折り返し（NAT のヘアピン）は見分けられない。
- **通信の形**: `CONNECT` のトンネル（HTTPS など）は、中身を覗かずに渡す。平文の HTTP の要求（`GET http://...` の絶対形）は、要求の行を通常の形に直し、`Host` を確かめた宛先に合わせ、プロキシ向けのヘッダ（`Proxy-Authorization`・`Proxy-Connection`）と接続を保つ指定を除き、`Connection: close` を付けて渡す。データは確かめた宛先にだけ届く。絶対形の `https://` の要求、利用者の情報（`user:pass@`）を含む URL、要求の行の対象に制御の文字を含む要求は断る。要求の頭は 16 KiB まで、頭を読み終えるまでの待ちは全体で 30 秒まで、同時の接続はコマンドごとに 64 までとする。同じ宛先の IP アドレスへ別の `Host` を送ること（CDN の上のドメイン・フロンティングなど）は防げない。届く先は確かめたアドレスだけである。
- **断ったことの伝え方**: 断った要求には、理由を本文にした 403 を返す（407、502 などの誤りも同じく理由を添える）。断った宛先と理由（`benitoiteh blocked network access to <host>:<port>: <理由>.`）は、`bash` の道具（tool）の結果に、出力の推定ではなく事実として添える。同じ行は一度だけ、100 行までとし、正規化できなかったホストは表示できる ASCII の 64 文字に切り詰め、元が長ければ `...` を付ける（最大 67 文字）。srt も、拒否の理由を道具（tool）の結果に添える（<https://github.com/anthropic-experimental/sandbox-runtime> のコミット `98a4016d27609ed34dd1fb43d23ed6efb6eeeb77` の `src/sandbox/sandbox-manager.ts`）。
- **子への伝え方**: 中継の方式では、子に通信できない印（`BENITOITEH_SANDBOX_NETWORK_DISABLED`）を付けない。プロキシの変数は、後述の「規則の後に必ず当てる変更」で入れる。プロキシの変数に従わないプログラム、名前の解決を自分で行うプログラム、UDP の通信は、外へつながらずに失敗する。
- **Linux の仕組み**: 今までどおりネットワークの名前空間を分け（`--unshare-net`。中にはループバックだけがある）、seccomp はこの方式でだけ IP のソケットを許す。補助のプロセス（sandbox helper）は、目的のプログラムを起動する前に、名前空間の中の `127.0.0.1:3128` で待ち受け、その記述子を制御の通り道（Unix のソケットの対）で `SCM_RIGHTS` により親へ渡す。親は、名前空間の外でその待ち受けを受け付け、宛先へつなぐ。補助が先にポートを取るので、中のプロセスは同じポートで偽の中継を開けない。名前空間の中の待ち受けを記述子で外へ渡す方式は、nono に倣った（<https://github.com/nolabs-ai/nono> のコミット `c657265f65457efbd0b4e9e2cf246bdeb45cbe22` の `crates/nono/src/sandbox/linux_namespace.rs`）。
- **macOS の仕組み**: 主のプロセスが呼び出しごとにループバックの空いたポートで待ち受け、Seatbelt の方針でそのポートへの外向きの接続だけを許す（`allow_loopback_port` と同じ規則）。Seatbelt の `localhost:<番号>` は `127.0.0.1` と `::1` の両方への接続を許すので、同じ番号で両方に待ち受ける（`::1` の番号がほかで使われていれば、別の番号で取り直す）。理由: 片方だけを持つと、ほかのプロセスがもう片方の同じ番号で待ち受けたときに、中継を通らずにそこへ届く。ループバックの待ち受けは手元のほかのプロセスからも届くので、呼び出しごとの乱数の合言葉を `Proxy-Authorization` の Basic の形で求め、プロキシの URL に含める。合言葉は、要求の行を解釈して断る・記録する前に確かめる。理由: 合言葉をセッションで一つにすると、コマンドの後に残った背景のプロセスが後の呼び出しの中継を使える。合言葉のない要求の記録を残すと、手元のほかのプロセスが道具（tool）の結果へ文を差し込める。2026-11-04 に macOS の実機で、合言葉を含む URL に curl が従うこと、合言葉のない要求が 407 になること、`127.0.0.1` と `::1` の同じ番号の両方が中継に届くこと、中継を飛ばす手元のほかのポートへの接続を Seatbelt が拒むことを確かめた。

制限モード（restricted mode）で `Http.Connect` を確認したスクリプトの実行も、通常モード（normal mode）と同じ中継で限る。`Http.Listen` を含むときは中継を使わず、IP の通信をすべて許す（前述の「制限モードの方針」）。中継の門は、宛先ごとに次の順で決める。

1. macOS の合言葉が合わない要求は 407 で断る（通常モード（normal mode）と同じ）。
2. 宛先が評価の例外の口（`127.0.0.1:<利用者が指定した番号>`）のときは、範囲・一覧・確認によらず通し、名前を解決せずに `127.0.0.1:<番号>` へ直につなぐ。例外の口は、利用者の設定の `[restricted] relay_loopback_port` か `exec` の `--relay-loopback-port` でだけ指定でき、利用者の設定で指定すれば `tui` と `acp` の制限モード（restricted mode）の実行でも効く。プロジェクトの設定、環境変数、ACP の要求、LLM の道具（tool）からは変えられない。`localhost`、`[::1]`、ほかのポートには効かない。
3. この実行の名指しの原子が宛先を覆うときは、尋ねずに通す。名前は一度だけ解決し、私的なアドレスに解けても断らない。名指しの原子は、その実行の報告の `Http.Connect` の原子のうち、全対象でなく、利用者が確認の画面（confirmation screen）で見た範囲の、全対象でない原子に覆われるものである。対話の確認の記憶と一回限りの承認はこの範囲を作るが、非対話（non-interactive）の `--allow` は名前だけの許可なので作らない。記憶の全対象の原子だけが狭い原子を覆う場合も作らない。
4. 名指しの原子が覆わない IP の宛先は断る。
5. 名指しの原子が覆わない名前は、`[restricted] allowed_domains`、このセッションで許した名前、この実行で許した名前の順で見て、通すときは一度だけ解決し、私的なアドレスを一つでも含めば断る。この実行で断った名前は尋ね直さず、対話の起動（`tui` と、`acp` の `--approval on-request`）で実行がまだ終わっていなければ確認を出し、それ以外は尋ねずに断る。許可は名前のすべてのポートに効くが、名指しの原子は原子のポートの閉区間にだけ効く。

宛先の名前は、ASCII の小文字にして末尾の点を一つだけ除き、各ラベルが空でなく ASCII の小文字・数字・`-` だけからなる名前として比べる。最後のラベルが数字だけか `0x` で始まる名前は、OS が IPv4 の別表記として読むので、名前として比べずに断る。IP は値で比べ、v4 を写した v6（`::ffff:a.b.c.d`）は v6 として扱う。角括弧の v6 のうち領域の印（`%`）を含む形は、`Ipv6Addr` で読めないので要求の形の誤りとして扱い、名指しの原子がその宛先を通すことはない。断った宛先と理由は、`bash` と同じ形で道具（tool）の結果に添える。確認の画面（confirmation screen）には、名指しの範囲があるときと例外の口があるときに、そのことを添える。

`Http.Connect` を含み `Http.Listen` を含まない実行では、処理系に `--http-proxy` を渡し、子の環境のプロキシの変数にも同じ URL を入れる。`Process.Run` で起動したプログラムも同じ中継を使う。`Http.Listen` を含むときは中継を立てず、上の表のとおり IP の通信をすべて許す。どちらも含まないときは中継を立てない。

中継を立てられないときは、通信を使えない実行や IP のすべてを使う実行へは切り替えず、道具（tool）の誤りにする。macOS では、子を起動する前に、ループバックの待ち受け、合言葉の乱数、待ち受けの糸、子に渡す方針のどれかを作れないときであり、子も補助も起動しない。Linux では、子を起動した後に、親が補助から中継の待ち受けを受け取れないか、待ち受けを中継につなげないときである。補助は待ち受けを親へ送った後に目的のプログラムを起動するので、これらの失敗では、目的のプログラムが動き始めてから止まることがある。このときは補助に止める合図を送り、子を回収してから道具（tool）の誤りにする。`bash` の通常モード（normal mode）の中継と、制限モード（restricted mode）の実行のどちらも同じに扱う（[道具](../01-agent/01-03-tools.md)の「benitoite_run（制限モード）」）。

### サンドボックスを掛けられないとき

【決定】サンドボックスを掛けられないとき（`sandbox-exec` がない、bubblewrap がない、特権を持たない利用者の名前空間を作れない、Landlock を持たないカーネル、seccomp を使えない）は、[セキュリティモデル](03-01-security-model.md)の「OS のサンドボックスを使えない環境」に従う。Landlock は、試作が要る規則（実行の権利と、ファイルの読み書きの権利）を持つ ABI の版 3 以上が使えなければ、使えないものとして扱う。部分的にだけ掛けられるときは、掛けられた範囲を利用者に示したうえで、掛けられないときと同じに扱う（制限モード（restricted mode）は止め、通常モード（normal mode）は `--no-sandbox` を指定したときだけ、サンドボックスなしで動く）。理由: 部分的なサンドボックスで続けると、利用者が掛かっているつもりの制限が掛かっていない状態になる。コンテナの中など外側で隔離されている環境を含め、制限モード（restricted mode）をサンドボックスなしで起動できる選択肢は設けない（2026-11-16 に設計者が承認した）。

### 拒否の検出

【決定】`bash` の結果をサンドボックスに拒否されたものと見なす条件は、Codex CLI の判定に倣う。終了状態が 0 でなく、2・126・127 でなく、出力に `operation not permitted`・`permission denied`・`read-only file system`・`sandbox` のいずれかを含むか、Linux で `SIGSYS` で終わったときとする（[先行事例](../08-appendix/08-01-prior-art.md)）。Linux では、終了状態 159 も `SIGSYS` と同じに扱う（通常の `exit(159)` も拒否と見なす）。見なしたときに結果に加える文は、[道具](../01-agent/01-03-tools.md)の「bash（通常モード）」で定める。誤って見なしても、加えるのは案内の文だけであり、操作を許す方向には働かない。

【決定】macOS では、拒否と見なしたときに、Seatbelt が記録した拒否の操作と対象（`file-write-create /path (bash)` の形）を結果に添える（2026-11-05 に設計者の指示で加えた）。方針の拒む規則（`deny default` と個別の `deny`）に、起動ごとの乱数の印を `with message` で付け、子が終わった後に `log show` で、送り手がカーネルの Sandbox の拡張であり、末尾にその印を持つ記録だけを読む。示すのは 10 件までとし、ファイル・通信・プログラムの起動の拒否を先に並べ、残りは数だけを示す。dyld が起動のたびに試みる `/dev/dtracehelper` への書き込みの拒否は除く。対象の名前の制御の文字は `?` に替える。理由: 推定の文だけでは、LLM はどの操作が拒まれたかを知らず、`escalate` を求めるべきかを誤りやすい。印で絞るので、同じ時刻のほかの起動の拒否は混ざらない。シェルは起動のたびに `sysctl` などを引いて拒まれるので、並べ方を変えないと、失敗の理由のファイルの拒否が上限の外に出る。記録を読むのに 1〜2 秒かかるので、拒否と見なしたときだけ読む。このため、拒否と見なさない失敗では、拒否の記録を示さない。

2026-11-05 に、オーケストレータが macOS 27.2 の `sandbox-exec` で、`deny default` と個別の `deny` の規則のどちらでも、印が記録の末尾に付き、子の終了の直後の `log show --last` で読めることを確かめた。Claude Code の sandbox-runtime も、方針の規則に `with message` で印を付ける（<https://github.com/anthropic-experimental/sandbox-runtime> のコミット `98a4016d27609ed34dd1fb43d23ed6efb6eeeb77` の `src/sandbox/macos-sandbox-utils.ts` の `renderRule`）。Linux では拒否の記録を読む仕組みを作らず、推定の文だけを加える。

### 子プロセスの環境

【決定】サンドボックスの中の子プロセスには、次の環境変数を設定する。

- `TMPDIR` をセッションの一時ディレクトリ（session temp directory）にする。
- `BENITOITEH_SANDBOX` に方針の名前を、`BENITOITEH_SANDBOX_NETWORK_DISABLED=1`（ネットワークを使えないとき）を設定する。Codex CLI の同じ働きの変数に倣う。理由: テストなどがサンドボックスの中で動いていることを知り、ネットワークを要するテストを飛ばせる。
- 通常モード（normal mode）の `bash` では、`NO_COLOR=1`・`TERM=dumb`・`PAGER=cat`・`GIT_PAGER=cat` を設定する。理由: 色の制御の文字とページャの待ちは、LLM に返す出力を読みにくくし、コマンドを止める。Codex CLI も同じ値を設定する。

【決定】`benitoiteh` が起動する子プロセスのうち、処理系、`bash`、`escalate` で外で動かすコマンド、`doctor` の確かめの環境は、`benitoiteh` の環境から、環境の規則（environment rules）を当ててから `benitoiteh` が必ず当てる変更を加えて作る（2026-11-04 に設計者が決めた）。通知のコマンド（利用者が設定したもの）と、ログインの `open`・`xdg-open` は、サンドボックスの外で動き、提供者（provider）のキーを除くだけである。画像の補助と `doctor` の `sandbox-probe` は、空の環境で起動する。

#### 環境の規則

環境の規則（environment rules）は、利用者の設定ファイルの `[environment]` の `rules` に書く行の並びである（[CLI と設定ファイル](../05-interface/05-01-cli.md)の「設定ファイル」）。空の環境から始め、行を上から順に一つずつ当てる。

| 行 | 働き |
|---|---|
| `allow <パターン>` | `benitoiteh` の環境の変数のうち、パターンに合うものを、その値で入れる。すでにある名前は、その値で置き換える |
| `deny <パターン>` | 今の環境から、パターンに合うものを除く。`set` で入れたものも除く |
| `set <名前>=<値>` | その名前に、その値を入れる。すでにある名前は置き換える。値は展開しない |

- パターンは、`*`（長さが 0 以上の任意の文字の並び）だけを特別に扱い、どの位置にも書ける。`*` を含まないパターンは、名前の全体と一致するものにだけ合う。名前とパターンは、ASCII の大文字と小文字を区別せずに比べる。理由: `deny *KEY*` を、小文字の `api_key` にも効かせる。
- 後の行が前の行に勝つ。たとえば、最後に `allow *` を置くと、前の `deny` は効かない。`set` の後に `deny <その名前>` か `deny *` を置くと、`set` は効かない。`set` の後の `allow` は、`benitoiteh` の環境にその名前があればその値に置き換え、なければ `set` の値を残す。先頭の行が `allow *` でなければ、合わない変数は受け継がない。
- 利用者が `rules` を書かないときは、`rules = ["allow *"]` と同じに扱う。つまり、提供者（provider）のキーの変数（後述の「規則の後に必ず当てる変更」）のほかは、すべて子に渡る（2026-11-04 に設計者が決めた）。2026-11-02 から 11-04 までの既定（秘密に見える名前の変数を除く）は改めた。理由: 名前による判定は経験則で、漏れと誤りを除けない。既定は Codex CLI と nono と同じく受け継ぐ形とし、秘密を除くかは、利用者が規則で決める。
- 利用者が `rules` を書いたときは、その並びだけを当てる（`allow *` を前に足さない）。理由: 書いた行の並びだけを読めば、子に渡る変数が分かる。

サンドボックスの中のコマンドは、`env` を打つだけで環境を LLM へ返せる。`GITHUB_TOKEN` や `AWS_SECRET_ACCESS_KEY` を LLM の提供者（provider）へ送りたくない利用者のために、秘密に見える名前を除く次の規則を、設定の例として示す。語の組は Codex CLI の既定の除外（`*KEY*`・`*SECRET*`・`*TOKEN*`。<https://github.com/openai/codex> のコミット `3026a8e54e0f48c4d8074cd700f35b0697abc329` の `codex-rs/protocol/src/shell_environment.rs`）に、パスワードと資格情報の語を足したものである。`gh` などに要る名前は、最後に `allow <名前>` を足して通す。

```text
allow *
deny *KEY*
deny *SECRET*
deny *TOKEN*
deny *PASSWORD*
deny *PASSWD*
deny *CREDENTIAL*
```

通す一覧と除く一覧、決まった値の設定は nono に倣った（<https://github.com/nolabs-ai/nono> のコミット `0e15816b2976cc0ac1db2bf1803307db78c79713` の `docs/cli/features/environment.mdx`）。nono は除く一覧がいつも通す一覧に勝つが、`benitoiteh` は行の順で決める。理由: 広く除いてから一部を通す形と、広く通してから一部を除く形を、同じ書き方で表せる。

【決定】nono の `env_credentials`（OS のキーストアなどから読んだ秘密を、通す一覧と除く一覧によらず子の環境に入れる仕組み。同じ文書の「Interaction with Credential Injection」）に当たる仕組みは、試作では作らない（2026-11-04 に設計者が決めた）。キーストアから読んだ秘密を子の環境に入れるかは、（docs/todo の TODO-424）で扱う。子に要る秘密は、利用者が `benitoiteh` の環境に置き、規則の `allow` で通す。

名前による判定は経験則である。秘密を名前に表さない変数（`MYSQL_PWD`、URL に埋め込んだパスワードなど）は、上の例の規則では除けない。確実に除きたい利用者は、`allow *` を置かず、要る名前だけを `allow` する規則を書ける。値の形で秘密を見分ける判定（Gemini CLI の `environmentSanitization.ts` の形）は、2026-11-04 に設計者が見送ると決めた。`SSH_AUTH_SOCK` などのエージェントの場所は秘密そのものではないので、上の例の規則でも残る（[秘密の入力](03-04-secrets.md)の「段 1: すでにある秘密の仲介役を使う」）。

#### 規則の後に必ず当てる変更

`benitoiteh` は、環境の規則（environment rules）の結果に、規則によらず次の変更を当てる。

- LLM の提供者（provider）のキーの変数（[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「処理系の起動」と、設定ファイルで提供者（provider）のキーとして参照した変数）を除く。規則で `allow` しても通さない。
- 中継の方式では、`HTTP_PROXY`・`HTTPS_PROXY`・`ALL_PROXY` と小文字の同じ三つに中継の URL を設定し、`NO_PROXY`・`no_proxy` を除く。通常モード（normal mode）の `bash` と制限モード（restricted mode）の実行のどちらも同じにする。理由: 利用者の環境の規則（environment rules）で `NO_PROXY` や古いプロキシの URL が残ると、子が中継を飛ばして宛先へ直につながろうとする。中継を飛ばした接続は、OS のサンドボックス（OS sandbox）が中継の口以外を拒むので、つながらずに失敗する。
- 【方針】ACP のクライアント（ACP client。T3Code など）がエージェントの起動環境に渡す MCP 接続・制御用の資格情報と設定の変数（`T3_ACP_MCP_*` と `T3CODE_*`。[ACP（エディタとの連携）](../05-interface/05-03-acp.md)の「信頼の境界と安全の原則」）を除く。規則で `allow` しても通さず、`set` や `*` を含まない `allow` で指定することも拒む。理由: 子プロセスがこれらの資格情報を使ってクライアント本体の MCP サーバを直に呼び、`benitoiteh` のサンドボックスを通らない操作をクライアントに行わせる道を塞ぐ。
- 外側の `benitoiteh` の印（`BENITOITEH_SANDBOX`・`BENITOITEH_SANDBOX_NETWORK_DISABLED` と、秘密の入力の補助の変数）を除き、今回の値を設定する。前述の `TMPDIR`、`BENITOITEH_SANDBOX`、`BENITOITEH_SANDBOX_NETWORK_DISABLED`、`NO_COLOR`・`TERM`・`PAGER`・`GIT_PAGER` と、秘密の入力の補助の変数（[秘密の入力](03-04-secrets.md)）である。
- `escalate` の一回の `PATH` から、書ける場所（writable roots）に届く項目を除く（前述の「通常モードの方針」）。

理由: 提供者（provider）のキーを除くことは、保証の N3 と R5 の本体であり（[セキュリティモデル](03-01-security-model.md)）、利用者の規則の書き誤りで崩さない。`benitoiteh` が設定する変数を規則で上書きできると、サンドボックスの印や一時ディレクトリ（session temp directory）の場所を、子に誤って伝える。規則がこれらを変えようとする書き方（`set` で提供者（provider）のキーや `benitoiteh` が設定する名前を書く、`*` を含まない `allow` で提供者（provider）のキーの名前を書く）は、黙って打ち消さず、設定の誤りとして起動を止める（[CLI と設定ファイル](../05-interface/05-01-cli.md)の「設定ファイル」）。理由: 黙って打ち消すと、利用者は通したつもりになる。

ローダとインタプリタに働く変数（`LD_PRELOAD`・`DYLD_INSERT_LIBRARIES`・`NODE_OPTIONS`・`PYTHONPATH` など）は、`benitoiteh` が必ず除く変数に含めず（利用者の規則で除ける）、利用者の規則の `set` でも設定できる。理由: 親の環境は利用者が設定したものであり、信頼の前提では信頼する側にある。nono はこれらを必ず除くが、nono は親の環境も信頼しない前提に立つ。LLM が子の環境にこれらを設定する道筋（Benitoite の `Process.Command` の `environment`）は、処理系が `LD_`・`DYLD_` で始まる名前を拒む。

### 主のプロセスの守り

【決定】Linux では、`benitoiteh` の主のプロセスは、起動の直後（補助の入口を分けた後、設定を読む前）に、自分をダンプできない形（`PR_SET_DUMPABLE` を 0）にする。できなければ起動しない。理由: 主のプロセスは、環境に LLM の提供者（provider）のキーを持ち、記憶に会話と認証のトークンを持つ。ダンプできない形のプロセスの `/proc/<pid>/environ`・`mem` などは root の持ち物になり、同じ利用者のほかのプロセスから読めず、ptrace でも接続できない（[proc_pid_environ(5)](https://man7.org/linux/man-pages/man5/proc_pid_environ.5.html) が `ptrace(2)` の `PTRACE_MODE_READ_FSCREDS` の確かめに従うとし、[ptrace(2)](https://man7.org/linux/man-pages/man2/ptrace.2.html) がダンプできない形のプロセスへの確かめを拒むとする）。サンドボックスの外で動くコマンド（`escalate` の一回と `danger-full-access`）は、主のプロセスと同じ利用者で動くので、これがないと `/proc/$PPID/environ` から提供者（provider）のキーを読める。2026-11-02 に、x86_64 の Linux 6.18.44 の root でない利用者で、これがない版ではこの読み取りが通り、ある版では拒まれることを確かめた。ダンプできない形は `execve` で起動したプログラムには継がれないので、利用者のプログラムのコアのダンプと解析の道具（tool）は変わらない。コアのダンプの上限（`RLIMIT_CORE`）は子に継がれるので使わない。

macOS では同じ手当てをしていない。2026-11-04 に macOS の実機（SIP は有効、開発者モードは無効）で、次のことを確かめた。

- `benitoiteh` のような ad-hoc の署名の実行ファイルの環境は、同じ利用者のほかのプロセスから `sysctl` の `KERN_PROCARGS2` で読める。`danger-full-access` の `bash` から `ps -E -p $PPID` と `KERN_PROCARGS2` で、主のプロセスの環境の提供者（provider）のキーを読めた。`escalate` の一回も同じ利用者でサンドボックスの外で動くので、同じく読める。Apple の署名のプラットフォームのプログラム（`/bin/sleep` など）の環境は、同じ利用者からも返らない。
- `workspace-write` のサンドボックスの中の `bash` からは読めない（`KERN_PROCARGS2` は `EPERM`、`ps` は起動できない）。
- 記憶は、資格のないプロセスの `task_for_pid` が `KERN_FAILURE` で拒まれる。`lldb` は、利用者に開発者の道具（tool）の使用の許可を求めて止まり、許可なしには接続できなかった。

【決定】macOS では対策を加えず、サンドボックスの外で動くコマンドが主のプロセスの環境を読めることを、保証の範囲の限界とする（[セキュリティモデル](03-01-security-model.md)の「保証しないこと」。2026-11-04 に設計者が決めた）。理由: サンドボックスの外で動くのは、利用者が一回ごとに承認した `escalate` と、利用者がサンドボックスを外すと選んだ `danger-full-access`・`--no-sandbox` だけである。また、そのコマンドは主のプロセスの環境を読めなくても、提供者（provider）のキーを置いたシェルの起動の設定や認証の情報のファイルを直に読めるので、環境だけを守る効果は限られる。キーを除いた環境で自分を起動し直す案は、起動の処理を増やす割に、塞げる道が一つだけなので採らない。

### 端末からの切り離し

【決定】道具（tool）が起動する子プロセスは、サンドボックスを掛けるかによらず、どの OS でも、新しいセッションで起動し、制御の端末を持たせない。Linux のサンドボックスの中では、bubblewrap の `--new-session` で切り離す（前述の「Linux のファイルシステムの見え方」）。macOS と、サンドボックスを掛けない Linux では、`benitoiteh` 自身を小さな補助として起動し、補助が `setsid` を呼んでから、目的のコマンド（macOS のサンドボックス（OS sandbox）では `/usr/bin/sandbox-exec`）を `exec` する。

```text
benitoiteh __session [--rlimit-cpu <秒>] [--rlimit-fsize <バイト>] -- <プログラム> <引数...>
```

- 補助は、設定、環境変数、標準入出力を読まず、引数のほかに何も解釈しない。`setsid` に失敗したら `exec` せず、「サンドボックスの掛け方」の補助のプロセス（sandbox helper）と同じ決まった終了状態で終わる。
- 資源の上限を指定したときは、`setsid` の後、`exec` の前に、補助だけに `RLIMIT_CPU` と `RLIMIT_FSIZE` を掛ける。値は正の整数で、一つの上限を二度指定したら失敗とする。すでに継いだソフト・ハードの上限が小さければ、その値までにする。上限を掛けられなければ `exec` せず終了状態 125 で終わる。指定しない上限は変えない。理由: 親の実行器に CPU の上限を掛けると、大量の出力の読み取りで親の CPU 時間が先に尽き、子の停止・回収と結果の出力ができなくなる。`rustix::process::{getrlimit,setrlimit}` の安全な API を補助で使えば、`unsafe` と `pre_exec` を使わずに子孫へ継がせられる。
- `setsid` の後、補助のプロセス（sandbox helper）の番号は新しいプロセスグループの番号にもなるので、「子プロセスの後始末」のグループへの合図はそのまま届く。`setsid` の前（補助が起動した直後）に止めるときは、グループに加えて子プロセスそのものにも合図を送る。
- 補助を挟む起動の時間の増え方を測って記録する。

理由: 端末に入力を差し込む操作（`TIOCSTI`）は、root でないプロセスには、その端末が自分の制御の端末であるときにだけ許される（XNU の `bsd/kern/tty.c` の `ttioctl_locked`、Linux の `drivers/tty/tty_io.c` の `tiocsti`（v6.12））。新しいセッションのプロセスは制御の端末を持たないので、端末の装置のファイルを開けても差し込めない。2026-10-18 に、テストで、macOS の Seatbelt の方針の中の子プロセスが、`/dev/tty` を読み取りで開いて `ioctl`（`tcgetattr`）を使えることを確かめた。方針の文で端末の装置を一つずつ拒む形は、装置の名前（`/dev/ttys*` など）を漏れなく挙げる必要があり、カーネルの判定ほど確かでない。`pre_exec` で `setsid` を呼ぶ形は `unsafe` が要る（[クレートの構成](../06-impl/06-01-crate-structure.md)の「lint と実装の規約」）。

### 子プロセスの後始末

【決定】道具（tool）が起動した子プロセスは、新しいプロセスグループで起動し、次の手順で止めて片付ける。

- 時間の上限と取り消しで止めるときは、止める合図（処理系には `SIGINT`、`bash` には `SIGTERM`）をグループに送り、10 秒で終わらなければ `SIGKILL` を送る（[道具](../01-agent/01-03-tools.md)の「bash（通常モード）」、[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「処理系の起動」）。画像の補助（`benitoiteh __image`）は、猶予を 1 秒とする。
- 子プロセスが終わった後（止めて終わったときを含む）は、グループに残ったプロセスに、すぐに `SIGKILL` を送る。理由: 子プロセスが終わった後に残るのは、道具（tool）の終わりより後まで動かすことを確認していない背景のプロセスである。合図を送ってから 10 秒待つ形にすると、背景のプロセスを残すたびに道具（tool）の応答が 10 秒遅れる。
- グループへは、子プロセスがまだ回収されていない間（終わったが終了の状態を受け取っていない間を含む）にだけ送る。終わりは、回収せずに知る形（`waitid` の `WNOWAIT`）で受け取り、グループに送ってから回収する。理由: 回収した後は、子プロセスの番号と同じ値のグループの番号が、別のプロセスに使い回されうる。macOS では、グループに残っているのが回収していないゾンビだけのとき、グループへの合図は `EPERM` で失敗する（2026-10-17 に macOS 27.0.1 で確かめた。回収した後は `ESRCH`）。子プロセスが終わった後にグループへ送る `SIGKILL` では、この `EPERM` を、送る相手がいないものとして扱う。

新しいセッションを作ってグループを抜けたプロセスには、グループへの合図が届かない。そこで、グループを抜けたプロセスを、OS ごとに次のように扱う。

【決定】Linux のサンドボックスの中では、bubblewrap の PID の名前空間で、グループを抜けたものを含めて子孫を残さない。

- 名前空間の pid 1 を、bubblewrap の回収の役のプロセスではなく、`benitoiteh` の補助のプロセス（sandbox helper）自身にする（bubblewrap の `--as-pid-1`）。補助のプロセス（sandbox helper）は、Landlock と seccomp を自分に掛けた後、目的のプログラムを新しいプロセスグループの子として起動する。名前空間の中で親を失ったプロセスを回収し続け、目的のプログラムが終わったら、同じ終了状態（合図で終わったときは 128 に合図の番号を足した値）で終わる。
- pid 1 が終わると、カーネルは名前空間の残りのプロセスに `SIGKILL` を送る（`pid_namespaces(7)`）。`--as-pid-1` のとき、外側の bubblewrap は pid 1 の終わりを受け取ってから終わる（bubblewrap の `bubblewrap.c` の `monitor_child`。v0.11.0 で確かめた）。2026-10-17 に、x86_64 の Linux 7.2.9 と bubblewrap 0.12.0（rootless の podman の中の、root でない利用者）で、新しいセッションでグループを抜けた子と、同じグループに残した子のどちらも、`benitoiteh` が bubblewrap の終わりを受け取った直後に一つも残っていないことを確かめた（`/proc` を待たずに一度だけ調べた）。
- 止める合図は、`benitoiteh` から補助のプロセス（sandbox helper）への制御の通り道で伝え、補助のプロセス（sandbox helper）が目的のプログラムのグループに送る。制御の通り道が閉じたとき（`benitoiteh` が強制終了されたときを含む）は、補助のプロセス（sandbox helper）がすぐに終わり、名前空間ごと終わる。理由: bubblewrap は `--new-session` で端末から切り離した新しいセッションを作るので、名前空間の中のグループの番号は外から分からない。外側の bubblewrap に合図を送ると、bubblewrap だけが終わり、`--die-with-parent` で名前空間が `SIGKILL` で終わるので、止める合図を中のプログラムへ渡せない。
- 制御の通り道は、補助のプロセス（sandbox helper）の標準入力にした Unix ドメインのソケットの対とする。目的のプログラムの標準入力は、そのソケットで記述子として渡し（`SCM_RIGHTS`）、補助のプロセス（sandbox helper）が受け取って自分の標準入力に置き換えてから、目的のプログラムを起動する。制御のソケットは、目的のプログラムへ受け継がれない記述子（`FD_CLOEXEC`）に移す。理由: 標準入出力のほかの記述子を受け継がせる形は、受け継いだ番号から記述子を扱うのに `unsafe` が要り、起動のときに `FD_CLOEXEC` を外すと、同時に起動したほかの子プロセスへも受け継がれうる。
- 補助のプロセス（sandbox helper）は、制限を掛けた後、目的のプログラムを起動する前に、自分をダンプできない形（`PR_SET_DUMPABLE` を 0）にする。理由: 目的のプログラムは補助のプロセス（sandbox helper）と同じ利用者、名前空間、Landlock の範囲にあるので、そのままでは `/proc/1/fd` や `pidfd_getfd` で制御のソケットを取り、止める合図を偽るか、通り道を開いたままにできる。

【決定】macOS と、サンドボックスを掛けない Linux（通常モード（normal mode）の `danger-full-access`）では、グループを抜けたプロセスを止める方法を持たない。macOS では、親を失ったプロセスの親は pid 1（`launchd`）になり（macOS 27.0.1 の `man 2 _exit`）、`benitoiteh` から子孫として辿れない。macOS 27.0.1 の SDK のヘッダには、子孫を引き取る仕組み（Linux の `PR_SET_CHILD_SUBREAPER`、FreeBSD の `PROC_REAP_ACQUIRE`）もない。

- 制限モード（restricted mode）で起動を許すプログラムが処理系だけのときは、グループを抜けるプロセスは生じない。処理系は、自分の子プロセスを新しいセッションやグループで起動する操作（`setsid`・`setpgid`・`process_group`）を持たず、OS のサンドボックス（OS sandbox）は処理系のほかのプログラムの起動を拒むからである。2026-10-18 に、`v0.0.7` のタグのソースに、これらの操作を呼ぶ箇所がないことを確かめた（`v0.0.6` でも同じであった）。処理系の版を取り込み直すときに、この点を確かめ直す。
- 利用者の設定で処理系のほかのプログラムを許したときは、macOS では、そのプログラムがグループを抜けて起動したプロセスを止められない。`Process.Run` の確認の画面（confirmation screen）でそう示す（[利用者の確認](03-03-approval.md)の「制限モードの確認」）。
- グループに `SIGKILL` を送った後、子プロセスの標準出力と標準エラー出力のパイプが 2 秒のうちに閉じなければ、パイプを持つプロセスが残っていると見なす。このときは、道具（tool）の結果と画面に、子孫のプロセスが残っている可能性を示す。制限モード（restricted mode）では、あわせてエージェントの一連の処理（run）を止める。理由: 確認していない背景のプロセスが動き続けるまま、次の実行の確認へ進まないためである。パイプを閉じたプロセスは、この方法では見つけられない。

通常モード（normal mode）で残りうるプロセスと、`benitoiteh` が強制終了されたときに macOS で残りうるプロセスは、[セキュリティモデル](03-01-security-model.md)の「保証しないこと」に書く。

Seatbelt の方針の文の細部は、上記実測のとおり必要最小限だけを個別に許す形に定めた（2026-11-16 に確定した）。`sandbox-exec` は、macOS 27.0.1 の `man sandbox-exec` で非推奨（DEPRECATED）とされており、将来の macOS で使えなくなる危険がある（docs/todo の TODO-433）。ネットワークをドメインで限る仕組み（Codex CLI の手元のプロキシ）は、`normal.network = "proxy"` として設けた。
