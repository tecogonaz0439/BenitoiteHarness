# Benitoite の処理系との連携

> この文書は、[英語版](../../../design/04-benitoite/04-01-benitoite-integration.md)（`docs/design/04-benitoite/04-01-benitoite-integration.md`）の日本語の訳である。訳の元: 英語版 `docs/design/04-benitoite/04-01-benitoite-integration.md`（blob `20af406f09d7b0113d92b08655cb4fe71a4943b0`）。英語版を正とし、食い違うときは英語版に従う。

- 状態: 確定
- 未決事項: （docs/todo の TODO-473）、（docs/todo の TODO-496）、（docs/todo の TODO-497）、（docs/todo の TODO-498）

## 目的と範囲

本章は、`benitoiteh` が Benitoite の処理系（`benitoite`）を使う方法を定める。対象は、処理系の見つけ方と機能の確かめ、Skill の文書の得方、処理系の起動の仕方、診断の受け渡し、実行の前の検査の報告（inspection report）の読み方、参照の文書の引き方である。処理系を起動する道具（tool。`check`・`run` など）の LLM から見た形は[道具](../01-agent/01-03-tools.md)で、起動した処理系に掛ける OS のサンドボックス（OS sandbox）は[OS のサンドボックス](../03-safety/03-02-sandbox.md)で、実行の前の確認（pre-run confirmation）は[利用者の確認](../03-safety/03-03-approval.md)で定める。

## 前提

- 対象とする処理系は、Benitoite の最新のリリース `v0.0.15` である。`v0.0.15` もソースコードだけのリリースであり、実行ファイルは配っていない（[Benitoite の CHANGELOG](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/CHANGELOG.md) の 0.0.15）。利用者は処理系をソースからビルドして用意する。
- 処理系の CLI は `check`・`run`・`test`・`fmt`・`skill`・`package` のサブコマンドを持ち、`--diagnostics=json` で診断を一行一件の JSON で標準エラー出力に書く（[CLI](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/design/06-tooling/06-01-cli.md)、[診断エンジン](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/design/02-impl/02-10-diagnostics.md)の「JSON format」）。`test` は、`--diagnostics=json` のとき、テストごとの結果と集計を一行一件の JSON で標準出力に書く（[Benitoite のリファレンス](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/reference/benitoite.md)の「16. Tests」）。
- `v0.0.7` は、`benitoiteh` の依頼（後述の「処理系への要望」）に応えて、次の機能を加えた（CHANGELOG の 0.0.7 の「Harness interfaces」、同梱の Skill の [Inspecting before execution](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/crates/benitoite-cli/skill/references/inspection.md)）。
  - `check --report=json`: `main` を実行せずに検査し、宣言したエフェクトの上限、読み込んだソースとその SHA-256、診断、`Process.shell` の参照の有無を、一つの JSON で標準出力に書く。
  - `test --check [--report=json]`: `test` と同じ選び方の対象を、テストを実行せずに検査する。
  - `run` と `test` の `--allow-effects=<名前,...>`: 実行の直前に検査した宣言の上限が、渡した集合に収まらなければ、`E0512` と終了状態 2 で実行を断る。
  - `--version=json`: 版、ビルドの情報、対応する出力の形式の版（`formats`）を返す。
  - `Process.Command` の `environment` で、`DYLD_`・`LD_` で始まる名前を設定させない。
  - `skill list` と `skill show`: 同梱の Skill の文書を、インストールせずに標準出力に書く。
- `v0.0.7` は、`language "0.0.6"` 以前の宣言を `E0908` にする。ローダの環境変数の拒否を互換性の変更として登録したためである。`language` の宣言を省いたファイルは、今の版の規則で検査する（CHANGELOG の 0.0.7）。
- `v0.0.15` は、`language "0.0.14"` 以前を E0908 にする。ソースと依存の変更を点検してから宣言と依存のハッシュを更新する（[CHANGELOG](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/CHANGELOG.md)の 0.0.15）。宣言を省いたファイルは現在の規則を使う。
- 処理系の静的な検査とエフェクトの上限の照合は、宣言した契約を比べるだけであり、実行時の権限制御と OS のサンドボックス（OS sandbox）を持たない。隔離は処理系を起動する側に委ねる（[Benitoite の SECURITY.md](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/SECURITY.md) の「What counts as a vulnerability」）。
- 処理系の実行ファイルは Wasmtime と Cranelift を含み、aarch64 の macOS のリリースのビルドで約 30 MB である（2026-10-18 に、`v0.0.7` のタグのソースからビルドしたもので 30,097,536 バイトを確かめた）。2026-10-27 に、オーケストレータが `v0.0.12` のタグのアーカイブからビルドした aarch64 の macOS の実行ファイルは 32,091,952 バイトであった（v0.0.12 で測った値であり、v0.0.15 では測り直していない）。

## 仕様

### 処理系をライブラリとして組み込まない理由

【決定】`benitoiteh` は処理系のクレートをライブラリとして組み込まず、処理系の実行ファイルを子プロセスとして起動する。理由: 処理系を組み込むと Wasmtime と Cranelift が入り、`benitoiteh` の実行ファイルが処理系と同じ 30 MB 前後になって、小さい実行ファイルという目標（[目的と設計原則](../00-overview/00-01-goals.md)の「性能の目標」）を満たせない。また、子プロセスにすれば、処理系にだけ OS のサンドボックス（OS sandbox）を掛けられる。

子プロセスにする代償は、起動のたびにプロセスの生成と処理系の初期化の時間がかかることである。2026-10-18 に、手元の macOS（Apple Silicon）で `v0.0.7` の処理系の一回の起動を測ると、`check --report=json` が約 22 ミリ秒（標準のモジュールを含めて 44 のソースを読む小さなスクリプト）、`--version=json` と `skill show` が約 5 ミリ秒であった。LLM の応答の時間（秒の単位）と比べて小さいので、子プロセスにする形を保つ。

2026-10-27 に、オーケストレータが同じ macOS（Apple Silicon）の条件で 30 回の中央値を測った結果は次のとおりである。`check --report=json` は、標準のモジュールを含めて 44 のソースを読む小さなスクリプトを使った。この結果はオーケストレータから受け取った測定であり、上の 2026-10-18 の測定とは別である。

| コマンド | v0.0.7 | v0.0.12 |
|---|---|---|
| `--version=json` | 5.8 ミリ秒 | 5.8 ミリ秒 |
| `skill show --format=json SKILL.md` | 5.6 ミリ秒 | 6.5 ミリ秒 |
| `check --report=json` | 13.6 ミリ秒 | 16.6 ミリ秒 |

この表は `v0.0.12` で測った値であり、`v0.0.15` では測り直していない。いずれも LLM の応答の時間と比べて小さく、子プロセスにする判断は変わらない。

### 処理系の見つけ方と版の確かめ

【決定】`benitoiteh` は、起動のときに一度だけ処理系を探し、以後はその絶対パスを使う。

1. 利用者の設定ファイルの `benitoite.path` に書いたパス（[CLI と設定ファイル](../05-interface/05-01-cli.md)の「設定ファイル」）。
2. なければ、`PATH` の中の `benitoite`。ただし、`PATH` の要素のうち、相対のパスと、プロジェクトのディレクトリ（project directory）とその下を指すものは飛ばす。理由: プロジェクトに置かれた `bin/benitoite` などを処理系として選ばないためである。

見つけたパスは、シンボリックリンクを解いた実のパスにして保持する。理由: セッションの途中で `PATH` やリンクの先が変わっても、確かめた実行ファイルだけを起動するためである。OS のサンドボックス（OS sandbox）で実行を許すファイルも、この実のパスで指定する（[OS のサンドボックス](../03-safety/03-02-sandbox.md)）。

【決定】処理系の実のパスは、OS の実行ファイルの形式のファイルであり、`#!` で始まるスクリプトでなく、書ける場所（writable roots。現セッションのプロジェクト、一時領域、追加の書ける場所（writable roots）、および設定の `normal.writable_roots` を含む。パス接頭辞と祖先ディレクトリの `(dev, ino)` の両方で確かめる）の外にあることを要する。Linux では静的リンクであることも要する。満たさなければ、制限モード（restricted mode）では起動を止める。規則と理由は、制限モード（restricted mode）で実行を許すプログラムと同じである（[OS のサンドボックス](../03-safety/03-02-sandbox.md)の「制限モードで実行を許すプログラム」）。処理系を包むシェルのスクリプト（Benitoite の Skill の評価の道具（tool）の `bin/benitoite` など）は、制限モード（restricted mode）の処理系として使えない。

【決定】起動のときに `benitoite --version=json` を実行し、標準出力の JSON を読む。次のすべてを満たすときだけ、処理系を使えるとする。

- 終了状態が 0 で、標準出力の全体が一つの完全な JSON のオブジェクトとして読め、`schemaVersion` が 1、`kind` が `"version"` である。
- `formats` の次のキーの配列が、どれも 1 を含む: `diagnostics`、`testResults`、`checkReport`、`testCheckReport`、`effectLimit`、`skillList`、`skillDocument`、`sourcePaths`、`importRoot`、`httpProxy`（[CLI](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/design/06-tooling/06-01-cli.md)の「Version and supported format queries」）。
  - `sourcePaths`: 根の下のモジュールの表示のパスが実のパスであり、同じモジュールは同じ表示のパスになる。
  - `importRoot`: `check`・`test`・`test --check`・`run` が `--root` を受け付ける。
  - `httpProxy`: `run` と実行する `test` が `--http-proxy` を受け付ける。

理由: 処理系の側は、使える機能を版の数の大小でなく、`formats` に `benitoiteh` の理解する版が含まれるかで判定するよう定めている（Inspecting before execution）。ソースからビルドした処理系は、版の数が同じでも、ビルドしたコミットによって機能が違いうる。`--version=json` を持たない `v0.0.6` 以前の処理系は、この問い合わせを使い方の誤りとして終わるので、使えないと判定される。

三つの印を必須にする理由: 印のない処理系の枝を残すと、表示のパスの誤りを補う回避策と、通信の方針を選ぶ枝を、本物の処理系で試さないまま残すことになる。どちらも安全の性質に関わる枝である。`benitoiteh` は最新のリリースの処理系を対象とするので、これらの印を持つ処理系を前提にする。

満たさないとき（処理系が見つからないときを含む）は、制限モード（restricted mode）では起動を止め、通常モード（normal mode）では Benitoite の道具（tool）を外して続ける。どちらも、理由を画面に示す。理由: 制限モード（restricted mode）の確認とサンドボックスは、後述の「実行の前の検査の報告」と、処理系の `--allow-effects` の照合に頼る。これらを持たない処理系では、確認したエフェクトを処理系に確かめさせられない。

【決定】`version`（版の数）と `build`（ビルドのコミットなど）は、セッションの記録のヘッダと `doctor` に示す。`version` が、`benitoiteh` のシステムプロンプトの対応の説明を確かめた版（`0.0.15`。後述の「取り込む文書と版」）と違えば、画面とセッションの記録に警告を出して続ける。理由: Skill の手順が変わると、システムプロンプトに書いた、Skill の手順と `benitoiteh` の道具（tool）の対応が合わなくなりうる。止めずに続けるのは、要る機能の有無は `formats` で確かめてあり、対応の食い違いは LLM の手数を増やしうるだけで、確認とサンドボックスを弱めないからである。`build` は実行ファイルの自己申告であり、同じ実行ファイルであることの証明には使わない（`dirty` の `null` は「変更なし」でなく「不明」を表す。Inspecting before execution）。

【決定】起動のときに、処理系の実のパスのファイルの SHA-256 を求め、セッションの記録のヘッダに書く。同じプロジェクトのディレクトリ（project directory）の直前のセッションまたは再開元の記録と値が違えば、処理系の実行ファイルが変わったことを、前と今の版とともに画面に示す。制限モード（restricted mode）ではこのとき確認を必須とし（2026-11-16 に決めた）、対話では変更確認の画面（confirmation screen）で利用者が許したときだけ進め、非対話（non-interactive）（`exec`）と `/new`・`/fork` では起動を止める。通常モード（normal mode）では従来どおり警告して続ける。理由: 処理系の実行ファイルの中身は、制限モード（restricted mode）の保証の前提である（[セキュリティモデル](../03-safety/03-01-security-model.md)の「保証しないこと」）。`build` の自己申告と違い、ハッシュは中身が変わったことを確かめられる。通常モード（normal mode）のプロジェクトや `normal.writable_roots` 以外を経由した意図しない置き換えを制限モード（restricted mode）の開始前に止める。

### 取り込む文書と版

【決定】LLM に見せる Skill の文書（`SKILL.md` と `references/` の下の文書）は、起動した処理系から `benitoite skill show --format=json <名前>` で得て、`benitoiteh` の実行ファイルには埋め込まない（2026-10-18 に設計者が承認した）。

- 名前は、`benitoite skill list --format=json` が返す一覧のうち、`SKILL.md` と、`references/` で始まるものに限る。ライセンスの文書は LLM に見せない。一覧は、初めて要るときに一度だけ得る。
- 得た本文は、セッションの間、主のプロセスのメモリに保ち、同じ名前を再び問い合わせない。`SKILL.md` は、どちらのモードでも起動のとき（システムプロンプトを作るとき）に得る（制限モード（restricted mode）では全文を、通常モード（normal mode）では名前と説明を、システムプロンプトに入れる。[文脈の管理](../01-agent/01-04-context.md)の「Benitoite の Skill の置き方」）。ほかの文書は、`benitoite_reference` と `benitoite_explain` で初めて求められたときに得る。
- 次のどれかに当たる問い合わせの結果は使わない。終了状態が 0 でない。標準出力が一つの完全な JSON のオブジェクトとして読めない。`schemaVersion` が 1 でないか、`kind` が `"skillDocument"` でない。`name` が求めた名前と違う。`byteLength` と `contentHash`（SHA-256）が `text` の UTF-8 のバイト列と合わない。起動のときの `SKILL.md` で当たれば、制限モード（restricted mode）では起動を止め、通常モード（normal mode）では Benitoite の道具（tool）と `<benitoite>` の節を外して続ける。道具（tool）の呼び出しで当たれば、その道具（tool）の誤りとして返す。
- `SKILL.md` の `contentHash` を、セッションの記録のヘッダに書く。システムプロンプトのハッシュ（同じヘッダ）も、得た `SKILL.md` によって変わる（[セッション](../01-agent/01-05-sessions.md)の「セッションの記録」）。
- `SKILL.md` の `{{benitoite-version}}` は、処理系が `skill show` で返すときに、自分の版に置き換えてある。`benitoiteh` は置き換えない。
- `SKILL.md` の先頭の HTML の注釈は、LLM に見せるときに除く（[文脈の管理](../01-agent/01-04-context.md)の「Benitoite の Skill の置き方」）。`SKILL.md` の手順は `benitoite` のコマンドを打つ前提で書いてあるので、`benitoiteh` の道具（tool）との対応は、システムプロンプトの側に書く（[文脈の管理](../01-agent/01-04-context.md)の「システムプロンプトの構成」）。

理由: 起動した処理系と同じ版の文書を LLM に見せられる。版の違う写しを埋め込むと、LLM が古い書き方で書き、検査で誤りになりうる（`v0.0.6` で `language "0.0.5"` が、`v0.0.7` で `language "0.0.6"` が `E0908` になった）。取り込み直しの手間と、実行ファイルの約 330 KB（`v0.0.7` の文書の大きさ）もなくなるので、文書を圧縮して埋め込むかの検討は要らなくなった。処理系は制限モード（restricted mode）の起動に要り、通常モード（normal mode）で処理系がないときは Benitoite の道具（tool）を外すので、処理系なしに文書だけが要る場面は生じない。問い合わせの時間は前述のとおり小さい。

【決定】処理系の Skill の写しは、`v0.0.15` のタグの `crates/benitoite-cli/skill/` 全体を `assets/benitoite/v0.0.15/skill/` に置く。同じディレクトリの `SOURCE.md` に元のタグ、写した日、元と先のパス、ファイルの数と合計のバイト数を書く。2026-12-09 に、設計者の指示で取り込み直した写しは 72 ファイル、508,525 バイトである。この写しは実行ファイルに埋め込まず、対応の説明を確かめた版の記録とする。古い `assets/benitoite/v0.0.14/` は消す。

写した本文は手で直さない。処理系の新しいリリースが出ても自動では取り込み直さず、設計者の指示で取り込み直し、そのときに対応の説明を見直す。2026-12-09 に、同じタグからビルドした処理系の `skill show --format=json SKILL.md` の名前、長さ、SHA-256 を確かめ、本文が写しの `{{benitoite-version}}` を `0.0.15` に置き換えたものと、改行を含めバイト列で一致することを確かめた（45,145 バイト、SHA-256 `87a94beee0c96075fcfcaf7710540b9114d49e83f0104c07d7061d666b1f93db`）。2026-12-05 にも、`v0.0.14` の写しについて同じ確かめをしている（44,457 バイト、SHA-256 `b73619ca72bb3b05c968562a86709d83dfef3860b88fce99917b76dfa81dec87`）。2026-10-27 にも、`v0.0.12` の写しについて同じ確かめをしている。2026-10-18 にも `v0.0.7` の写し（60 ファイル、328,650 バイト）について、同じ版の本文との一致を確かめている。

### 処理系の起動

【決定】`benitoiteh` は、処理系を次の形で起動する。オプションはスクリプトのパスより前に置く。`run` のスクリプトのパスより後の引数はスクリプトに渡る（Inspecting before execution）。

| 用途 | コマンドライン |
|---|---|
| 版と機能の確かめ | `benitoite --version=json` |
| Skill の文書 | `benitoite skill list --format=json`、`benitoite skill show --format=json <名前>` |
| 検査 | `benitoite check --diagnostics=json <スクリプトかプロジェクトのディレクトリのパス>` |
| テストの検査 | `benitoite test --check --diagnostics=json [--root=<プロジェクトのディレクトリ>] <パス>...` |
| 実行の前の検査 | `benitoite check --report=json <スクリプトかプロジェクトのディレクトリのパス>` |
| テストの実行の前の検査 | `benitoite test --check --report=json <パス>...` |
| 実行 | `benitoite run --diagnostics=json --allow-effects=<名前,...> [--http-proxy=<中継の URL>] --work=<プロジェクト> --tmp=<実行ごとのディレクトリ> <スクリプトかプロジェクトのディレクトリのパス> [スクリプトの引数...]` |
| テスト | `benitoite test --diagnostics=json --allow-effects=<名前,...> [--http-proxy=<中継の URL>] --work=<プロジェクト> --tmp=<実行ごとのディレクトリ> <パス>...` |
| 依存の記録の更新 | `benitoite package update --diagnostics=json [<別名>] <プロジェクトの根>` |

- `run` と `test` には、いつも `--allow-effects` を付ける。エフェクトがないときは `--allow-effects=` とする（空の集合）。理由: 省くと、処理系は上限を掛けない。渡す集合は後述の「実行の前の検査の報告」で定める。
- 【決定】`Http.Connect` だけを確認した実行では、`run` と実行する `test` に `--http-proxy=<中継の URL>` を付ける。`--allow-effects` の後、基点と入口の前に置く。検査（`check` と `test --check`）には付けず、`Http.Listen` を含む実行にも付けない。理由: 処理系は `run` と実行する `test` だけでこの指定を受け付け、検査では使い方の誤りにする（処理系の 06-01「Options」）。値は `http://[利用者:合言葉@]127.0.0.1:<ポート>` の形（macOS）か `http://127.0.0.1:3128`（Linux）であり、macOS では利用者の情報（合言葉）を含む。道具（tool）の結果、確認の画面（confirmation screen）、診断の文には示さない。
- 入口は、単一ファイルの入口（`.bnt` のファイル）と、プロジェクトの入口（`main.bnt` を持つディレクトリ）の二つとする。ディレクトリは `main.bnt` を入口にし、その直下の `package.bnt` の設定と依存を使う。ファイルは隣の `package.bnt` を読まず、依存を宣言できない（`E0932`）。名前が `package.bnt` のファイルは、`benitoite_run` ではリンクを解いた後の実のパスの名前で判定し、処理系を起動せずに道具（tool）の誤りにする。`benitoite_check` と `benitoite_test` は名前を検査せず、処理系を起動して使い方の誤りを受け取る。理由: 処理系は `package.bnt` を入口にできず（[CLI](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/design/06-tooling/06-01-cli.md)の「Specifying directories (first release)」）、起動すれば同じ誤りを処理系の診断として返すだけである。リンクの名前で判定を逃れさせないため、要求した名前ではなく開いた後の実のパスで見る。
- ディレクトリは[道具](../01-agent/01-03-tools.md)の「道具の定義の共通の規則」の `search_path` で解き、ファイルは `open_file` で開く。入口の形は、どちらもリンクを解いた後の実のパスの種類（ファイルかディレクトリか）で決める。確認の後、処理系を起動する直前に、実のパスの種類が確認した入口の形と同じか確かめ直し、違えば実行せずに `The path is no longer the entry form that was inspected. Call the tool again to inspect it.` を道具（tool）の誤りとして返す。理由: 要求したパスの種類をそのまま使うと、解決の間に差し替えられたときに入口の形を取り違える。確認を待つ間の差し替えは、確認した上限と依存を変えうる（後述の「実行の前の検査の報告」）。
- `--work` には、どの入口でも `benitoiteh` のプロジェクトの実のパスを渡す。`--tmp` には、実行ごとにセッションの一時ディレクトリ（session temp directory）の下へ新しく作ったディレクトリの実のパスを渡す。生成には `safe_fs` の `create_dir_root`（`mkdirat`、0700 の親の下で 0o755）を使い、16 バイトの乱数を十六進にした `run-<32 桁>` の名前とする。既にある名前は EEXIST として 8 回まで名前を替え、それでも作れなければ道具（tool）の誤りにする。`--tmp` は、`benitoite_test` ではセッションの一時ディレクトリ（session temp directory）のパスを受け付けるときだけ実行の直前に作り、受け付けないときは作らない。`benitoite_run` と `benitoite_scratch` は、受け付けるかによらず実行の直前に作る。実行の前の検査の問い合わせのためには作らない。実行ごとには消さず、セッションの終わりの一時ディレクトリ（session temp directory）の削除に任せる。理由: 推測できない新しい名前を使えば、前の実行の残ったプロセスが置いたリンクやファイルを再利用しない。作った後にその名前がリンクに差し替えられても、`{tmp}` への書き込みは OS のサンドボックス（OS sandbox）の方針（セッションの一時ディレクトリ（session temp directory）の下）に留まる。`--secrets` は渡さない。渡さないため、`{secrets}` を要するスクリプトは R0302 で実行の前に止まる。理由: ハーネス（harness）は秘密の範囲を登録しない（[利用者の確認](../03-safety/03-03-approval.md)の「制限モードの確認」）。処理系 v0.0.15 は、UTF-8 でない値、`?`・`[`・`]`・`{`・`}`・`*`、空の要素・`.`・`..`・バックスラッシュ・NUL を含む値を `--work`・`--tmp` に登録できない（[registration.rs](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/crates/benitoite-cli/src/cli/registration.rs) の `parse_path` と [scope.rs](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/crates/benitoite-core/src/types/scope.rs) の `PathPattern::parse`・`Path::parse`）。この規則をハーネス（harness）の側でも写して渡す前に確かめ、値は絶対のパスであることも確かめる。受け付けない値のときはその基点を渡さない。渡さなかった基点と理由を道具（tool）の結果に一行で示す。その基点を要するスクリプトは R0302 で止まる。ただし、プロジェクトの実のパスが UTF-8 でないときやバックスラッシュを含むときは、処理系が作業ディレクトリを読めず、基点によらずどの実行も止まる（前からの振る舞い）。
- `run --preflight=json` は使わない。理由: 処理系は確認の返事を待たずに実行を続けるので確認の関門にならず、`--version=json` の `formats` にも載らない。確認の画面（confirmation screen）は、実行の前の `check --report=json` の報告で既に作る。
- 検査（`check --diagnostics=json`・`test --check --diagnostics=json`）と実行の前の検査（`check --report=json`・`test --check --report=json`）には、`--work`・`--tmp` を渡さない。理由: 処理系は、基点の登録を `run` と実行する `test` だけが受け付け、検査では使い方の誤りにする（[CLI](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/design/06-tooling/06-01-cli.md)の「Preflight report」）。
- ほかのサブコマンド（`fmt`・`skill install`・`package` の `add` と `move`）は起動しない。`package` では `update` だけを `benitoite_package_update` の下見から起動する。
- `package update` の出力は、`v0.0.15` の `crates/benitoite-cli/src/cli/tools/package/mod.rs` の `mod text` の文の形（`updated dependency`・`unchanged dependency`・`no dependencies with hash to update`、`hash:`・`effects:`・`components:` の行と、効果の差の続きの字下げ 11 文字、部品の続きの 14 文字）を厳密に読む。知らない行、同じ別名の二度目、別名の食い違い、`\t` 以外の制御文字、`in <file>` が根の `package.bnt` と一致しないときは、書かずに処理系の出力を読めなかったものとして返す。読んだ結果と、下見の前の内容 B0、下見の後の内容 B1 を照らし、`updated` の塊があるときだけ B1 が B0 と違い、無いときは等しいことを確かめる。食い違えば書かずに誤りにし、macOS では本物の `package.bnt` を B0 に戻し、Linux では段の場所 S を捨てる。終了状態が 0 のときだけ書き、2（字句・依存の検証・読み書き・使い方の誤り）と 3（処理系の内部の誤り）のときは書かずに診断を返す。
- `package update` の時間の上限は 30 秒とし、過ぎたら `SIGINT` を送る。`--work`・`--tmp` は渡さない（`package` は受け付けない）。Linux では、セッションの `sandbox/` の下に作った段の場所 S に B0 の写しを置き、根を S に重ねて起動する。下見の後は、処理系の終わり方によらず B1 を読む。macOS では本物を B0 に戻し、ハーネス（harness）が起動した子の番号の一時ファイル `<根>/.package.bnt.package-<pid>` だけを消す。子の番号が処理系の番号と同じであることを、補助と `sandbox-exec` が exec で置き換わる形で確かめた枝では、ほかの番号の一時ファイルは名前を結果に報告するだけで失敗にしない。確かめられない枝では、消さずに名前を示して失敗にする。下見の後に `package.bnt` が無ければ、B0 を新しく作る形で書き戻してから一時ファイルを片付け、`PACKAGE_MISSING_AFTER` の道具（tool）の誤りにする。Linux では、S の `package.bnt` をリンクを辿らずに読み、本物の `package.bnt` が B0 のままであることを確かめる。本物を戻す処理も、本物の根の一時ファイルを探す処理もしない。S はどの終わり方でも消し、消せなければそのことを結果に書く。子のプロセスが残りうるかもしれないときは、S をまだ書き換えうるので、B1 を候補にせず、会話を止める。
- `benitoite_check` と `benitoite_test` は、検査にも実行にも `--doc` を付けない。理由: 文書の例を含むテストは `testCheckReport`・`testResults` の形式 2 と `docExample`・`docSummary` を扱う必要がある。試作は形式 1 の通常のテストを対象とし、検査と実行で選ぶ対象を揃える（[リファレンス](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/reference/benitoite.md)の「Documentation examples」）。
- 作業ディレクトリはプロジェクトのディレクトリ（project directory）とする。
- 環境変数は、`benitoiteh` の環境から LLM の提供者（provider）のキーの変数（`OPENAI_API_KEY`・`ANTHROPIC_API_KEY`・`GEMINI_API_KEY`・`DEEPSEEK_API_KEY` と、設定ファイルで提供者（provider）のキーとして参照した変数）を除いて渡す。理由: LLM が書いたスクリプトが `Process.Environment` でキーを読み、出力に含めて LLM の提供者（provider）へ送ることを防ぐ。Benitoite の事前検討（pre-study）でも同じ対策が挙がっている（Benitoite の事前検討（pre-study））。そのほかの変数は、利用者の環境の規則（environment rules）で選ぶ（既定はすべて受け継ぐ。[OS のサンドボックス](../03-safety/03-02-sandbox.md)の「環境の規則」）。
- 標準入力は、利用者の端末につながない。道具（tool）の引数（`stdin`）で文字列が渡されたときは、それを書いてから閉じ、渡されないときは空（`/dev/null`）にする。理由: 子プロセスが利用者の端末の入力を奪うと、取り消しの操作ができなくなる（[道具](../01-agent/01-03-tools.md)の「benitoite_run（制限モード）」）。
- 標準出力と標準エラー出力は、子プロセスが終わるまで読み続ける（上限を超えても読むのをやめない）。受け取った出力の扱い（LLM に返す末尾、`spill/` に残す量、捨てた量の表示）は、[道具](../01-agent/01-03-tools.md)の「出力の切り詰め」で定める。理由: 読むのをやめると、子プロセスがパイプの書き込みで止まる。末尾を返す道具（tool）では、途中で受け取りをやめると、本当の末尾（失敗の理由や集計）が失われる。ただし、検査の報告と問い合わせの結果は、標準出力の全体を一つの JSON として読む必要があるので、16 MiB を上限とし、超えたら読むのをやめて子プロセスを止め、報告が読めないものとして `The inspection report from benitoite exceeded 16 MiB and was not read. Pass fewer or narrower paths.` を道具（tool）の誤りとして返す。理由: 報告の `sources` は、対象（入口）ごとに、読み込んだ標準のモジュールを含むソースの記録を繰り返し持つ。2026-10-18 に `v0.0.7` で測ると、対象一つにつき約 9 KB であり、約 1,900 の入口を持つディレクトリを `benitoite_test` に渡すと上限に届く。上限を設けないと、大きな報告や壊れた処理系の出力で主のプロセスのメモリを使い尽くしうる。検査（`check --diagnostics=json` と `test --check --diagnostics=json`）の標準エラー出力も、診断を一件も落とさずに読む必要があるので、同じく 16 MiB を上限とし、超えたら読むのをやめて子プロセスを止め、`The diagnostics from benitoite exceeded 16 MiB and were not read. Check fewer or narrower paths.` を返す。理由: 処理系は、取り込んだモジュールの診断を入口ごとに繰り返す。2026-10-18 に `v0.0.7` で、300 の入口が取り込む一つのモジュールに誤りを置くと、診断は 302 行、121 KB になった。末尾だけを残す形では、どの診断が落ちたかが分からない。
- 時間の上限（`run` と `test` の既定 120 秒、検査と実行の前の検査の既定 30 秒、問い合わせの既定 10 秒）を過ぎたら、`SIGINT` を送る。処理系は `run` と `test` では `SIGINT` を受けるとリソースを解放して終了状態 130 で終わる（[CLI](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/design/06-tooling/06-01-cli.md)の「Exit status」）。送ってから 10 秒で終わらなければ `SIGKILL` を送る。利用者の取り消しも同じ手順で止める（[エージェントのループ](../01-agent/01-01-agent-loop.md)の「取り消し」）。
- スクリプトとテストの対象のパスは、範囲の判定（[道具](../01-agent/01-03-tools.md)の「道具の定義の共通の規則」）に使った、シンボリックリンクを解いた絶対の実のパスで処理系に渡す。理由: 判定したものと処理系が読むものを揃える。LLM が渡した相対のパスをそのまま渡すと、`-` で始まるパスが処理系のオプションとして読まれうる。
- 子プロセスは新しいプロセスグループで起動し、止めるときはグループに送る。理由: 通常モード（normal mode）でスクリプトが起動した外部コマンドも、あわせて止めるためである。終わった後に残ったプロセスの片付けと、グループを抜けたプロセスの扱いは、[OS のサンドボックス](../03-safety/03-02-sandbox.md)の「子プロセスの後始末」で定める。
- 検査、実行の前の検査、問い合わせは、利用者のスクリプトを実行しない（報告の `executed` は偽に決まっている）が、書ける場所（writable roots）を一時ディレクトリ（session temp directory）だけ、ネットワークを使えない方針の OS のサンドボックス（OS sandbox）の中で起動する（[OS のサンドボックス](../03-safety/03-02-sandbox.md)の「制限モードの方針」）（2026-10-18 に設計者が承認した）。理由: 検査でも、定数の評価と外部の関数の宣言の照合のために WASM の部品をコンパイルする（Inspecting before execution）。処理系の欠陥で検査の途中に予期しない操作が起きても、範囲を狭めておく。通常モード（normal mode）でも、サンドボックスの方針（sandbox policy。`danger-full-access` を含む）によらず、この方針で起動する。ただし、通常モード（normal mode）で、サンドボックスを掛けられない環境で `--no-sandbox` を指定してサンドボックスを外したときは、サンドボックスを掛けずに、ほかの道具（tool）の子と同じく端末から切り離して起動する（2026-10-18 に決めた【決定】）。`--no-sandbox` を指定しても、サンドボックスを掛けられる環境では、`bash` と同じく問い合わせもサンドボックスの中で起動する。通常モード（normal mode）で、サンドボックスの方針（sandbox policy）が `workspace-write` か `read-only` なのにサンドボックスを掛けられず、`--no-sandbox` もないときは、起動を止める（[OS のサンドボックス](../03-safety/03-02-sandbox.md)の「サンドボックスを掛けられないとき」）。`danger-full-access` でサンドボックスを掛けられないときだけ、Benitoite の道具（tool）を外して続ける。理由: 利用者がサンドボックスを外すと決めたときは、`bash` も `benitoite_run` もサンドボックスの外で動くので、問い合わせだけを止めても範囲は狭まらない。

### 終了状態と診断の受け渡し

【決定】`check` と `run` の終了状態は、処理系の定め（0 成功、1 スクリプトの実行の失敗、2 検査の誤り・エフェクトの上限を超えたこと・使い方の誤り、3 処理系の不具合、130 中断）のとおりに解釈する。`run` は `Process.exit(code)` で任意の値で終わりうるので、標準エラー出力に処理系の形式の JSON の報告があるかで、処理系の失敗とスクリプトの終了を区別する（処理系の定めた方法である）。`try e or die` の失敗は、終了状態 1 と `kind` が `"die"` の報告で示されるので、スクリプトの実行の失敗として扱う（[CLI](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/design/06-tooling/06-01-cli.md)の「Exit status」）。

検査（`check --diagnostics=json` と `test --check --diagnostics=json`）について、2026-10-18 に `v0.0.7` で次のことを確かめた。警告だけのときは、終了状態 0 で終わり、診断を標準エラー出力に書く。検査の誤りのときは 2 で終わる。使い方の誤りも 2 で終わり、標準エラー出力に JSON でない文（`error: directory … has no main.bnt` など）を書く。使い方の誤りを診断の形で示すときは、`code` と `primary` を `null` にする。どの場合も標準出力は空である。

【決定】検査の結果は、終了状態と診断の行から次のとおり分ける。

| 終了状態と診断 | 分類 |
|---|---|
| 0 で、診断がない | 通った |
| 0 で、診断が警告だけ | 通った（診断を示す） |
| 2 で、`code` と `primary` の少なくとも一方が `null` でない `error` の診断が一つ以上ある | 検査の誤り |
| 2 で、`error` の診断が、`code` と `primary` がともに `null` のもの（使い方の誤りの形）だけ | 使い方の誤り（最初のその診断の `message` を理由とする） |
| 2 で、診断の行がない | 使い方の誤り（標準エラー出力の最初の空でない行を理由とする） |
| 上のどれでもないとき（0 で `error` の診断がある、2 で警告だけ、3、そのほかの値、時間切れ、上限を超えた出力） | 処理系の不具合（理由を一行で示す） |

理由: 終了状態 2 は検査の誤りと使い方の誤りを兼ねるので、診断の行の有無で分ける。`error` の診断があるのに 0 で終わったもの、`error` の診断がないのに 2 で終わったものは、処理系の定めに合わず、通ったとも誤りとも判定できない。位置が `null` の `error` の診断（読めない下のディレクトリによる発見の失敗など）は検査の誤りとして扱い、通ったと示さない。

【決定】`run` と `test` が終了状態 2 で終わり、`code` が `"E0512"` の診断があり、その `primary` の `file` が対象のファイルかディレクトリの下にあるときは、診断に加えて `The script changed after the effects were confirmed and now declares more effects, a wider effect range, or a higher execution limit. Call the tool again to inspect it and ask the user.` を返す。理由: `benitoiteh` は直前の報告の集合を `--allow-effects` に渡すので、`E0512` は、報告の後にスクリプトか、それが取り込むモジュールが変えられたときに起きる。`benitoite_test` にディレクトリを渡したときは、報告の後にディレクトリの下に入口のファイルが加えられたときにも起きる。この診断は標準エラー出力から読むのでスクリプトが偽れるが、LLM への説明にだけ使い、確認とサンドボックスの判定には使わないので、偽っても新しい操作は許されない。

診断の欄は、2026-10-18 に `v0.0.7` で確かめたとおり、`kind`、`severity`、`code`、`message`、`primary`（`file`、`start`（`line`・`column`・`offset`）、`end`（同じ欄）、`label`）、`secondary`（`file`・`start`・`end`・`label` を持つ要素の配列）、`notes`（文字列の配列）、`helps`（`message` と `edits` を持つ要素の配列。`edits` は `file`・`start`・`end`・`replacement` を持つ要素の配列）である。`relatedInformation` の欄はない。`line` と `column` は 1 から数え、`column` は Unicode のスカラー値で数える（タブも 1 桁と数える）。`offset` はバイトで数える。`file` は、処理系に渡したパスの形のまま書かれる。

【決定】標準エラー出力の各行のうち、JSON のオブジェクトとして読めて、診断の欄をすべて持つ行を診断とし、ほかの行（欄が欠けるか、欄の型が違う行を含む）をスクリプトの出力とする。`code` と `primary` は `null` でもよい。実行の前の検査の報告（inspection report）では、報告の `diagnostics` の配列の各要素を診断とする（報告の診断は、標準エラー出力の診断と同じ欄を持つ）。診断は、LLM に返すときに次の文章の形に変える。

```text
error[E0405] src/report.bnt:12:5: <message>
  12 |     bind total <- List.sum(items)
     |     ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^ <primary の label>
  note: <secondary の label> (src/lib.bnt:3:1)
  note: <notes の各要素>
  help: <helps の message>
    replace 12:20-12:25 with "xs"
    replace src/lib.bnt:3:1-3:4 with "ys"
```

- 見出しの語は `severity` で決める（`error[…]`・`warning[…]`）。
- `primary` の `label` が空でなければ、`^` の印の後に空白を一つ置いて添える。
- `secondary` の各要素は、`note: <label> (<path>:<line>:<column>)` の行で示す。並びは、`secondary`、`notes`、`helps` の順とする。
- 修正案の置き換えは `replace <line>:<column>-<line>:<column> with <replacement>` の形で示し、`replacement` は JSON の文字列の形（引用符で囲み、改行などをエスケープする）で書く。`edits` の `file` が `primary` の `file` と違うときは、範囲の前にパスを置く（`replace <path>:<line>:<column>-<line>:<column> with ...`）。
- 示すパスは、プロジェクトのディレクトリ（project directory）の下のものはプロジェクトからの相対のパスとし、ほかは絶対のパスとする。理由: `benitoiteh` は処理系に絶対の実のパスを渡すので、処理系が書くパスは絶対のパスになる。相対のパスにすれば、LLM がそのまま `read` と `edit` に渡せ、結果も短くなる。
- `code` が `null` の報告（`kind` が `"die"` の失敗終了と、報告の中の使い方の誤り）は、角括弧のコードを省き、`error src/main.bnt:8:3: explicit failure exit` の形で始める。位置（`primary`）が `null` のときは、位置を省く。注記（`message: ...`・`cause: ...`）は、ほかの診断と同じく `note:` の行で示す。
- 位置の行のソースは、`benitoiteh` がファイルから読んで添える。理由: JSON は位置だけを持ち、ソースの行を含まない。LLM はソースの行が添えてあると、直す箇所を `read` で読み直さずに済む。
- 添える行を読むときは、そのモードの `read` の道具（tool）と同じ規則（読める範囲、読まないファイル、パスの解き方、64 MiB の上限。[道具](../01-agent/01-03-tools.md)の「道具の定義の共通の規則」）を当て、通常のファイルの一行だけを読む。位置がファイルの中にないとき（最後の行より後など）は、行を添えずにパスと位置だけを示す。添える行を読んでも、読んだファイルの版を記録しない（[道具](../01-agent/01-03-tools.md)の「読んでから直す規則」の、読んだことに数えない）。理由: 標準エラー出力の診断は、スクリプトが偽れる（`Console.Write` だけで、診断の形の行を書ける）。偽の診断の位置を親が無条件に読むと、子プロセスにも LLM の道具（tool）にも許していないファイルを、親が代わりに読んで LLM に送ることになる。`read` と同じ規則を当てれば、添える行は LLM が `read` で読めるものに限られる。版を記録しないのは、LLM が見たのは一行だけであり、ファイルの全体を読んだ前提で書き換えさせないためである。報告の診断はスクリプトの実行の出力でないが、報告にはスクリプトが選んだファイルの名前が含まれ、表示用のパスは OS のパスに戻せるとは限らない（Inspecting before execution）ので、同じ規則を当てる。
- 添える行は 2,000 文字で切り、切った先には `^` の印を付けない。切る前の文字列に対して制御の文字を `\u{…}` の形に展開するので、表示の文字数は 2,000 を超えうる。印の前の部分は、元の行のタブをタブのまま写し、ほかの文字を空白に置き換えるが、制御の文字を展開した行では印の位置が元の行と揃わないことがある。範囲が複数の行にわたるときは、最初の行の終わりまで印を付ける。幅のない範囲（始まりと終わりが同じ位置）には `^` を一つ付ける。
- 位置のファイル（`primary` の `file`）が、そのモードの `read` が開かないもの（読まないファイルの規則に当たるもの、読める範囲の外のもの、ないもの）である診断は、文で示さない。件数だけを `<n> diagnostics in files that benitoiteh does not read are not shown.`（一件のときは `1 diagnostic in a file that benitoiteh does not read is not shown.`）で示す。`secondary` と `edits` の要素も、ファイルが `read` の開かないものであれば示さない。理由: 処理系は、ディレクトリの下の `.env.bnt` と `.git/` の下の `.bnt` のファイルも検査し（[道具](../01-agent/01-03-tools.md)の「書いた後の検査（制限モード）」）、`message` に識別子を引く。2026-10-18 に `v0.0.7` で、`.env.bnt` に書いた識別子 `SECRET_TOKEN_abc` が診断の `message` に現れることを確かめた。行を添えないだけでは、`read` で読めないファイルの内容の一部が、`message` と `label` を通じて LLM に渡る。この規則の後も、`read` で読めるファイルの診断の文に、そのファイルが取り込むモジュールの識別子が含まれることは防がない。
- 重さ（`severity`）、コード、文（`message`）、位置のファイルのパス、位置（始まりと終わり）が同じ診断は、一つにまとめる。位置のファイルがない診断（シンボリックリンクを辿らずに調べる）は、重さ、コード、文、位置が同じでも、位置のファイルがある診断とは別のものとして扱う（重なりの鍵に表示のパスを含めるため）。位置のない診断を、位置のある同じ診断から除く規則は、[未実装の案](../proposals.md#位置のファイルがない診断を位置のある同じ診断から除くこと)に置く。理由: 処理系は、取り込んだモジュールの診断を、そのモジュールを取り込む入口ごとに繰り返す（前述の「処理系の起動」の 16 MiB の上限）。印 `sourcePaths` のない処理系（`v0.0.7` から `v0.0.14` まで）は、下のディレクトリにある入口が取り込んだモジュールの表示のパスを、`<入口のディレクトリ>/<モジュールのパス>` の形に誤った。2026-10-18 に `v0.0.7` で、`Lib/Other.bnt` を取り込む `Lib/Text.bnt` を含むディレクトリを検査すると、`Lib/Other.bnt` の誤りが、ない `Lib/Lib/Other.bnt` の誤りとしても出ることを確かめた。同じ形の誤りは、報告の `sources` の `displayPath` と `edits` の `file` にも現れた（docs/todo の TODO-495）。印 `sourcePaths` を必須にした処理系は実のパスを報告するので、この誤りは起きない。2026-10-18 に、点検で、`read.exclude` で除いたモジュールを取り込むファイルと、誤った表示のパスに当たるファイルを LLM が書くと、除いたファイルの診断の文が LLM に渡ることを本物の処理系で確かめた。この経路も、同じ理由で生じない。重なりとして除けなかった、ないファイルの診断は、前の規則で件数だけになる。
- 修正案（`helps` の `edits`）は、置き換えの範囲と文字列のまま示す。`benitoiteh` は置き換えを当てない。理由: Benitoite の処理系も置き換えを当てず、当てるのは利用者か LLM であると定めている（Benitoite の設計書 02-10「Suggestions」）。
- 誤りが多いときは、`error` を先に、出た順に最大 20 件を示し、残りの件数を `[<n> more diagnostics not shown. Fix the ones above, then check again.]`（一件のときは `[1 more diagnostic not shown. Fix the ones above, then check again.]`）で示す。数えるのは、前の規則でまとめて除いた後に、文で示す対象として残った診断である。解決は先頭の 1,000 件までとし、残りは `[<n> diagnostics were not inspected. Resolution is limited to the first 1000 diagnostics.]` で件数だけを示す。

【決定】`test` の結果は、標準出力の各行のうち、JSON のオブジェクトとして読めて `kind` が `"test"` か `"testSummary"` の行から作る。失敗したテストは、名前、位置、`failure` の `reason`・`message` を示す。位置は、`reason` が `"assert"` のときは外れた表明の位置（`primary`）とし、`primary` が `null` のときと、ほかのときはテストの関数の位置（`location`）とする。`reason` が `"assert"` のときは、比べた二つの値（`left`・`right`）も示す。`reason` が `"exit"` で `die` の欄があるときと、`reason` が `"runtime"` のときは、その報告を上の診断と同じ形に変えて示す。失敗したテストが書いた出力（`stdout`・`stderr` の欄）は、末尾を添える（量は[道具](../01-agent/01-03-tools.md)の「出力の切り詰め」）。JSON として読めない行のうち、`{` で始まらない行は、出力としてそのまま示す。`{` で始まる行が `test`・`testSummary` として読めないときは、不正な行として件数だけを示す。

【方針】結果の行の `file`、`location` の `file`、`failure` の `primary` の `file`（`reason` が `"assert"` と `"runtime"` のとき）、`die` の `primary` の `file` のどれかが、そのモードの `read` が開かないもの（読まないファイルの規則に当たるもの、読める範囲の外のもの、ないもの）である失敗したテストは、名前、文、`left`・`right`、出力、`die` と `runtime` の報告を示さず、件数だけを示す。成功と失敗の数には含める。判定は診断と同じ部品で行い、除いたパスの存在を調べず、位置のファイルのパスそのもので判定し、解決の上限も同じに当てる。解決の上限を超えた行と、取り消しの後に残った行は、判定をしていないので示さず、件数だけを示す。理由: 診断の位置のファイルを `read` が開かないときに件数だけを示す規則（前述）と同じである。処理系はディレクトリの下の `.env.bnt` と `.git/` の下の `.bnt` も入口として選ぶので、テストの名前、表明の文、比べた値を通じて、`read` で読めないファイルの内容の一部が LLM に渡りうる。`die` の `notes` は、`die` を書いたモジュールの文字列（`message: ...`）を含み、`runtime` の `message` も実行中の値を含みうるので、行の `file` だけでなく、行に含まれるすべての位置のファイルを調べる。

この規則は、印 `sourcePaths` のない処理系（`v0.0.7` から `v0.0.14` まで）では安全側に倒した制約を伴った。これらの処理系は、下のディレクトリのモジュールの中で外れた表明の `primary` の `file` を、誤った表示のパス（ないパス）で示した。2026-10-18 に `v0.0.7` で、`t5/Lib/T.bnt` が取り込む `Lib/Help.bnt` の表明が外れると、`primary` の `file` が `t5/Lib/Lib/Help.bnt` になることを確かめた。そのため、正当な失敗も件数だけになった。印 `sourcePaths` を必須にした処理系は実のパスを報告するので、この制約は生じない。

【決定】`test` の標準出力は行ごとに読み、テストの結果の一行を 16 MiB まで、保つ失敗の行を 1,000 件かつ合わせて 16 MiB までとする。超えた行は件数だけを示す。テストの名前、`failure` の `message`、`left`・`right` は、改行と制御の文字を目に見える形に逃がして一行にし、1,980 文字・8,000 バイトで切る。テストの名前と `failure` の `message` は、失敗の件数に応じた予算（1 件なら 8,000 バイト、20 件なら 128 バイト）も使う。理由: 処理系はテストが書いた出力を上限なく行の欄に保つ。文に改行を入れれば、偽の失敗の行や集計の行を結果の中に作れる。

【決定】テストが通ったと示すのは、集計の行（`testSummary`）が一つあり、終了状態が 0 で、`failed` が 0、`filesNotRun` が 0、`interrupted` が偽で、`completed` が真で、不正な行と長すぎる行がないときだけとする。`passed` と `failed` がともに 0 でも、この条件を満たさなければ通ったと示さない。条件を満たし、`passed` と `failed` がともに 0 のとき（空のディレクトリなど）は、通ったと示す代わりに `No tests ran.` を示し、誤りの印を付けない。理由: 空のディレクトリでは、処理系は終了状態 0 で、集計の数をすべて 0 とする（2026-10-18 に `v0.0.7` で確かめた）。これを通ったと示すと、LLM がテストを書いていないのに確かめを終えたと受け取りうる。誤りの印を付けないのは、処理系が失敗としていないからである。集計の行がないときは、集計がないことを示す。`filesNotRun` が 0 でないときは、実行しなかった入口の数を示す。理由: 処理系の側は、エフェクトの上限で全体を断ったときにも、`passed` と `failed` が 0 で `filesNotRun` が入口の数の集計を書き、この条件で成功を見分けるよう定めている（Inspecting before execution）。集計の行がないのは、処理系が途中で終わったことを示しうる。この結果は、LLM と利用者に示すためだけに使い、確認とサンドボックスの判定には使わない（[セキュリティモデル](../03-safety/03-01-security-model.md)の「信頼の境界」）。

### 実行の前の検査の報告

実行の前の確認（pre-run confirmation。[利用者の確認](../03-safety/03-03-approval.md)）には、実行するプログラムのエフェクトが要る。

【決定】`benitoite_run` は確認の直前に `check --report=json` を、`benitoite_test` は `test --check --report=json` を実行し、その報告から、確認とサンドボックスに使うエフェクトを得る。`benitoiteh` はスクリプトのソースからエフェクトを読まない。理由: `v0.0.6` までは、`benitoiteh` が字句の単位で `main` のシグネチャを読んでいた。この読み取りは処理系の構文を `benitoiteh` の側でもう一度実装するものであり、構文が変わると、誤って少ない集合を読みうる。報告は、処理系が型の検査を終えたプログラムから作る。

【決定】確認が要るときは、報告を二度得る。一度目の報告で確認の要否を決めて確認を求め、利用者が許した後に、実行の直前にもう一度報告を得る。二度目の報告の集合（`Assert.Check` を除く）が、確認を経て広げた範囲（[利用者の確認](../03-safety/03-03-approval.md)の「制限モードの確認」）に収まるときだけ、二度目の報告の集合で実行する（`--allow-effects` とサンドボックスの方針（sandbox policy）も、二度目の報告の集合から作る）。収まらなければ実行せず、後述の `E0512` のときと同じ英文を返す。確認が要らないときは、報告を一度だけ得る（2026-10-18 に設計者が承認した）。理由: 試作の確認の流れは、道具（tool）が確認の要求を返し、ループが確認を受けた後に同じ呼び出しを改めて実行する形であり（[道具](../01-agent/01-03-tools.md)の「web_fetch」）、ループには一度目の報告を二度目の呼び出しへ渡す口がない。二度目に得れば、報告を得てから実行するまでの間（スクリプトが変えられうる間）も短くなる。

報告は処理系の言明として、処理系の実行ファイルを信頼する範囲で信頼する（[セキュリティモデル](../03-safety/03-01-security-model.md)の「信頼の境界」）。理由: 報告を作る検査は利用者の関数を実行せず、検査の前に値を求める `const` は、リテラル、定数、構築子、演算子などの純粋な式に限られ（[Benitoite のリファレンス](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/reference/benitoite.md)の「8. Constants and type aliases」）、外部の WASM の部品はコンパイルしても実体化も呼び出しもしない（同リファレンスの「2. The command line」）。このため、スクリプトは報告の中身を自分の出力で書けない。ただし、報告の診断の文には、スクリプトが選んだ名前（識別子、ファイルの名前、文字列）が含まれうるので、LLM に渡す内容としては信頼しない（[セキュリティモデル](../03-safety/03-01-security-model.md)の「関係する者と信頼」の、LLM が読む内容）。

【決定】報告を確定した結果として使うのは、次のすべてを満たすときだけとする。条件は、処理系の側が確定した集合として使ってよいとする条件（Inspecting before execution）に、`benitoiteh` の側の確かめを加えたものである。

- 終了状態が 0 である。
- 標準出力の全体が一つの完全な JSON のオブジェクトとして読める。欄は名前で読み、欄の並びと空白に頼らない（処理系の側は、欄の順序を契約に含めない）。
- `schemaVersion` が 1、`kind` が `"checkReport"`（テストでは `"testCheckReport"`）、`status` が `"ok"`、`complete` が真、`executed` が偽である。
- `version` が文字列で、`build` がある。
- `aggregateEffects` が `null` でなく、`basis` が `"declaredUpperBound"` で、`expanded` の名前がすべて、後述の知る名前である。

満たさないときは実行しない。`status` が `"checkError"` なら、報告の `diagnostics` を前述の診断の形に変えて返す。ほかのとき（使い方の誤り、処理系の不具合、中断、読めない報告、知らない名前）は、処理系の誤りとして理由を一行で返す。理由: 処理系の側は、不完全な報告、`null`、知らない状態と名前を、空の集合として読まないよう求めている。`v0.0.6` までの字句の読み取りは、読めないときに最大の集合とみなして確認を求めた。報告では、読めないことは処理系の誤りか検査の誤りを示し、`--allow-effects` には集合を名前で渡すので、知らない名前を含む集合を処理系に渡せない。

知るエフェクトの名前は、`--allow-effects` が受け付ける次の 14 とする（Inspecting before execution）: `State`、`Console.Read`、`Console.Write`、`File.Read`、`File.Write`、`Process.Run`、`Process.Exit`、`Process.Environment`、`Clock.Time`、`Random.Generate`、`Http.Connect`、`Http.Listen`、`Log`、`Assert.Check`。報告の `expanded` は `IO.All` を開いた原子の名前で書かれる。

【決定】`benitoite_run` と `benitoite_scratch` は、報告の各 Target の `entryForm` を、ハーネス（harness）が渡した入口の形と照合する。欄が無いときと `null` は渡した形を使い、知らない綴りと文字列でない値は報告を無効にする。`benitoite_test` は照合しない。理由: `benitoite_test` の報告は Target ごとに入口の形を持ち、ファイルとディレクトリを混ぜた対象を一つの報告として返すため、一つの形に照合すると正しい報告まで無効にしうる。入口の形は確認の記憶の鍵にも、一回限りの許可の集合にも入れる（[利用者の確認](../03-safety/03-03-approval.md)の「制限モードの確認」）。ACP の `allow_once`、記憶に足せないときの一回限りの集合、非対話（non-interactive）の `--allow` の枝も、確認した形を再検査と実行の直前まで運ぶ。確認の後、実行の直前には、実のパスの種類が確認した入口の形と同じか確かめ直す（前述の「処理系の起動」）。

`Log` は `Console.Write` と `IO.All` から独立した原子の名前である。既定では標準エラー出力に書くが、ファイルなどに出す受け手の `File.Write` などは別のエフェクトとして残り、その確認と OS の制限も別に掛ける。一時的なスクリプト（scratch script）では `Log` を確認なしの既定に含める（[利用者の確認](../03-safety/03-03-approval.md)の「一時的なスクリプト」）。`benitoite_run` と `benitoite_test` はこの確認なしの範囲（auto-run effects）を引き継がず、`Log` を確認の画面（confirmation screen）と増加の判定に含める。無効なログの水準でも宣言の上限から `Log` を除かない。標準の `Failure.Fail[E]` は入口で処理しないと E0506 となり、`Fail` は報告と `--allow-effects` の名前に含めない（[リファレンス](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/reference/benitoite.md)の「Inspection reports」「10. Effects」「Structured logging and source locations」）。

【決定】報告と各対象に加わった `intervalAnalysis` は読み飛ばし、受け入れの条件にも許可にも使わない。`complete` は型とエフェクトの検査と契約の取り出しの完全さであり、局所の区間分析の `coverage` とは独立している。`coverage: "all"` を要求せず、`all` や警告がないことを安全や実行の成功の証明としない。要約は道具（tool）の結果として LLM に渡さず、局所の警告は通常の診断で説明する。理由: 追加の欄は報告の形式の版と受け入れの規則を変えない（[リファレンス](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/reference/benitoite.md)の「Interval analysis coverage」、同梱の Skill の `references/inspection.md`「Local interval analysis」）。未知の値、未対応の構文、分析の予算切れだけを理由に `uses` を広げない。

ファイルの単位の `uses` は各最上位の関数の宣言と合わさり、使わない追加のエフェクトも報告に残る。関数のソースの行だけから集合を決めず、合わさった宣言の上限を報告から得る（同リファレンスの「File-level effect declarations」）。

【決定】確認とサンドボックスの方針（sandbox policy）に使うエフェクトは、報告の `aggregateEffects.expanded` とする（`main` では `main` の宣言の上限、テストでは選んだテストの関数の宣言の上限の和）。処理系に渡す `--allow-effects` も同じ集合とし、前に確認した範囲（[利用者の確認](../03-safety/03-03-approval.md)の「制限モードの確認」）がこれより広くても、広い範囲を渡さない。理由: 渡す集合を今回の報告の集合に限れば、報告の後にスクリプトが変えられてエフェクトが増えたとき、処理系が実行の直前の検査で `E0512` を返して実行を断る。サンドボックスの方針（sandbox policy）と処理系の照合も、同じ集合で揃う。

【決定】`Assert.Check` は、確認の画面（confirmation screen）に示さず、確認が要るかの判定（前に確認した範囲より増えたか）にも数えない。ただし、`--allow-effects` に渡す集合からは除かない。理由: `Assert.Check` はテストの関数の契約の一部であり（`main` には書けない。`E0415`）、表明が外れたときにそのテストを失敗にするだけで、プログラムの外に作用しない。処理系の側は、確認の画面（confirmation screen）で省くときも許す集合から落とさないよう求めている。落とすと、`Assert.Check` を宣言したテストが `E0512` で断られる。

【決定】報告の `processShellReference`（`main` の契約、テストでは各対象の値）が `"present"` で、エフェクトに `Process.Run` を含むときは、確認の画面（confirmation screen）に、スクリプトが標準のシェルの関数（`Process.shell`）を参照していることと、制限モード（restricted mode）ではシェルの起動を OS のサンドボックス（OS sandbox）が拒むことを示す（[利用者の確認](../03-safety/03-03-approval.md)の「制限モードの確認」）。`"absent"` を、シェルや別の言語の処理系が起動されないことの証明として扱わない。理由: この値は到達性の解析でなく、検査したプログラム全体での式の参照を数えたものであり、`"present"` も呼び出しが起きることを示さない（Inspecting before execution）。制限モード（restricted mode）の保証は、OS のサンドボックス（OS sandbox）の実行の制限に置く（[セキュリティモデル](../03-safety/03-01-security-model.md)の「保証しないこと」）。

【決定】確認の結果をセッションの記録に書くときは、報告の `sources` のうち `kind` が `"user"` のものの表示用のパスと `contentHash` を添える。理由: 後で記録を調べるときに、どの内容のスクリプトについて確認したかを辿れる。ただし、このハッシュは後の実行が同じ内容を読むことを保証しない（処理系の側の限界。[セキュリティモデル](../03-safety/03-01-security-model.md)の「保証しないこと」）。

【決定】報告の `aggregateEffects.bounds`（`main` では `main` の、テストでは全テストの和）を、確認するエフェクトの範囲として読む。`bounds` は名前と範囲の原子の配列で、範囲は `all`・`pathExact`・`pathTree`・`endpoint` の四種とする。`bounds` が無い、配列でない、または `expanded` の名前に原子が一つも無いときは、その名前を全対象とする。`expanded` に無い名前と知らない名前の原子は報告を無効にする。要素がオブジェクトでない原子と、`name` が文字列でない原子も報告を無効にする。知らない種類、欄の壊れた原子、名前と種類の合わない原子（`File.Read` の `endpoint`、範囲を取らない名前の `pathTree` など）、読めないパス・ポート・ホストは、その原子を全対象とする。パスはバイト列を `/` で分けて検証し、絶対でない、UTF-8 でない、空の要素・`.`・`..` を含む、末尾が `/` である、NUL か `\` を含むものを読めないとする。`Path::components()` は `.` と重なった `/` を消すので、検証にも比較にも使わない。一つの報告で読む原子は千個までとし、超えたら名前ごとに全対象へ畳む。この畳みは報告を読むときだけに行い、記憶は畳まない。`Assert.Check` の原子は範囲の判定と記憶から除く。基点付きの範囲は処理系が `all` に写すので、そのまま全対象として扱う。理由: 報告の範囲を狭く読み違えると、利用者が確認していない対象を実行する。読めない範囲は全対象に倒せば、確認を求めすぎる側にだけ誤る。

【決定】記憶した範囲が今回の範囲を覆うかは、同じ名前の一つの原子で覆うかで判定し、複数の原子の和では判定しない。処理系の被覆の規則（[Effects](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/design/01-spec/01-07-effects.md)の「Closed scope arguments」）に合わせる。全対象は同じ名前の何でも覆い、今回の全対象を覆うのは記憶した全対象だけである。`pathTree(P)` は要素の並びで `P` が `Q` の先頭に一致する `pathExact(Q)` と `pathTree(Q)` を覆い、`/` の木はすべての絶対パスを覆う。`pathExact(P)` はバイトで同じ `pathExact(P)` だけを覆う。`endpoint` はホストとポートの閉区間の両方が含まれるときに覆う。ホストはラベルの境界で比べ、`one(N)` は空でない一つのラベルの下の `exact`、`many(N)` は一段以上下の `exact`・`one`・`many` を覆う。IP は `std::net` で読んで族の中でビットで比べ、v4 と、v4 を写した v6 を別のものとして扱う。名前と IP は互いに覆わない。大文字と小文字は字句のまま比べる。どの原子も自分自身を覆う（反射的である）。理由: 再検査は、確認で記憶した同じ原子に覆われることに頼る。ここが崩れると、確認の直後に必ず実行を拒むことになる。

【決定】報告の `limits` を、実行の上限として読む。main の報告では最上位と対象の両方に同じ値が置かれるので、食い違えば報告を無効にする。テストの報告では対象ごとに読む。四つの欄（`maxCallStack`・`wasmMemory`・`wasmFuel`・`wasmTransfer`）の値・`bytes`・`source` を事実に残す。`null`・型違い・`bytes` の無い値・u64 で読めない値は「不明」とし、`limits` の全体が無い報告（古い処理系）は「欄なし」とする。不明と欄なしは報告を無効にしないが、不明の値は記憶にも一回限りの集合にも入れない。`run` の報告で、最上位に `limits` があり、対象の `limits` が欠ける報告は、報告を無効にする。比べ方は、欄なし同士は比べず、記憶に値が無い欄は処理系の既定を基準にして、`source` が `default` なら上がったとせず、`default` でない値（`commandLine`・`entryPackage`）と不明は上がったとする。記憶に値がある欄は、今回の値（既定でも）が記憶より大きければ上がったとする。欄が無い報告は、記憶に値がある欄だけ上がったとする。値同士は欄ごとに `bytes`（`wasmFuel` は `value`）を u64 で比べ、記憶は欄ごとの最大値とする。`status: "ok"` なのに `limits` が `null` の報告は、確認の画面（confirmation screen）に「処理系が上限を報告しなかった」と示し、確認の後の再検査でも実行を断る。理由: 上限を読めないまま実行すると、利用者が確認した値より大きい上限で動く。読めない値は上がった側に倒す。

【決定】報告の `contracts` と `proofSteps` は読まない。`contracts` の `observed` は検査の時点の解決であり、実行の時点の範囲を保証しない。確認と実行の方針は `bounds` と `limits` だけで決める。

【決定】処理系の `--allow-effects` は名前だけを受け付け、範囲付きの書き方は使い方の誤りになる。このため、二度目の報告から実行までの間に範囲が広がったこと・上限が上がったことは、`E0512` では捉えられない。`benitoiteh` が拒めるのは、確認から再検査までの間の広がり・上がりである。範囲と上限の再確認は確認の画面（confirmation screen）の措置であり、実行を保証しない（[利用者の確認](../03-safety/03-03-approval.md)の「制限モードの確認」）。

【決定】報告の `sources` のうち `kind` が `"user"` のものに、そのモードの `read` が開かないソース（読まないファイルの規則に当たるもの、読める範囲の外のもの）があるときは、その実行を「読まないファイルを取り込む実行」とする。判定は診断と同じ部品で行い、除いたパスの存在を調べず、位置のファイルのパスそのもので判定し、解決の上限も同じに当てる（解決の上限を超えたソースは、読まないものとして数える）。加えて、表示のパスを解いて `read` が開けたファイルでも、その内容の SHA-256 がそのソースの `contentHash`（`algorithm` が `"sha256"`）と一致しなければ、読まないソースとして数える。アルゴリズムが `"sha256"` でないときと、内容を読めないときも同じとする。同じ表示のパスのソースが二つ以上あるときは、ハッシュの違うものを別々に調べる（2026-10-18 に設計者が承認した）。理由: 表示のパスを解いて読めたファイルが、検査に使った内容と同じであるとは限らない。処理系のハッシュは、検査に使った元のバイトの全体に掛かる（Inspecting before execution）ので、内容を照合すれば区別できる。2026-10-18 に、二回目の点検で、（docs/todo の TODO-495）の誤った表示のパスに読める囮のファイルを置き、除いたディレクトリに下位のパッケージを置くと、除いたモジュールのソースが囮の表示のパスだけで報告され、パスだけの判定では読めるソースに見えることを、本物の処理系で確かめた。この囮は、ハッシュの照合で見分けた。印 `sourcePaths` を必須にした処理系は実のパスを報告するので、この形の囮は生じないが、内容の照合は残す。報告の後にファイルが変わったときも一致しなくなるが、確認を求める側に倒れるだけである。対話では、エフェクトが確認した範囲に収まっていても、確認なしの範囲（auto-run effects。一時的なスクリプト（scratch script））に収まっていても、毎回確認を求め、確認の画面（confirmation screen）に `Imports files that benitoiteh does not read: <n>` を示す（パスは示さない）。非対話（non-interactive）では、`--allow` の範囲に収まっても実行せず、`<paths> import files that benitoiteh does not read; run them interactively to confirm.` を道具（tool）の結果として返す（`<paths>` は指定した対象の表示用のパスを `, ` で繋いだもの）。`benitoite_run`、`benitoite_test`、`benitoite_scratch` に当てる。理由: 2026-10-18 に、点検で、`read.exclude` で除いたモジュールを取り込む読めるテストが `Assert.equal(actual: Keys.token(), expected: "")` と書くと、除いたモジュールの文字列が表明の `left` に出ることを、本物の処理系で確かめた。`benitoite_run` の `Result.Error(Keys.token())` でも、同じく `[stderr]` に出る。前述の件数だけを示す規則は位置のファイルで判定するので、読めるファイルの中で外れた表明の値は防げない。値の流れを `benitoiteh` の側で追うことはできないので、取り込むこと自体を利用者に確かめる。非対話（non-interactive）で断るのは、利用者が読まないと決めたファイルの内容を LLM に渡してよいかを、`--allow` のエフェクトの名前では表せないからである。

【決定】プロジェクトの入口で、依存の `path` が入口の根から `..` で上る場合、その依存の設定とモジュールは、ハーネス（harness）が読まないソースとして扱う。処理系の依存の表示のパスは、根の表示に書いた `path` を `..` を解かずに連ねたものであり、ハーネス（harness）の `resolve` は `..` を含むパスを開かないためである。ハーネス（harness）のプロジェクトの中を指していても同じである。対話では、その依存を取り込む実行のたびに確認を求め、非対話（non-interactive）では断る（前述の読まないソースの扱いと同じ）。プロジェクトの中の `path "vendor/textkit"` のような依存は読めるので、この扱いにならない。

【決定】`benitoite_scratch` では依存を宣言できない（E0932）ので、読まないソースは、一時ディレクトリ（session temp directory）の下で読まないファイルの規則に当たるモジュール（一時ディレクトリ（session temp directory）そのものが除外に当たる場合を含む）からだけ生じる。理由: 処理系（`v0.0.15`）は、ファイルを渡したときの単一ファイルの入口で `dependency` を E0932 で断る（[CLI](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/design/06-tooling/06-01-cli.md)の「Specifying directories (first release)」）。

【決定】`benitoite_test` の対象には、`.bnt` のファイルのほか、ディレクトリも受け付ける。同じパスを重ねて指定したときは一つにまとめてから渡す。理由: 対象の選び方（下のディレクトリの辿り方、下位のパッケージを除く規則など）は、`test --check` と `test` が同じ処理で行う（[CLI](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/design/06-tooling/06-01-cli.md)の「Non-executing inspection report for tests」）。`v0.0.6` までは、`benitoiteh` が選び方を作り直すとエフェクトを読んだファイルの組と処理系が実行するファイルの組がずれうるので、ファイルだけに限っていた。報告と実行の間にディレクトリにファイルが加えられても、加わったファイルのテストのエフェクトも `--allow-effects` で照合される。

### 参照の文書と診断の説明

【決定】`benitoite_reference` の道具（tool。[道具](../01-agent/01-03-tools.md)の「benitoite_explain と benitoite_reference」）は、処理系から得た Skill の `references/` の文書（前述の「取り込む文書と版」）を名前で返す。名前は、`references/` と拡張子 `.md` を除いたもの（`idioms`・`grammar`・`inspection`・`stdlib/IO.File` など）とし、`references/<名前>.md` が一覧にあるものだけを受け付ける。`stdlib/index` はモジュールの一覧である。名前を省いたときと、一覧にない名前を指定したときは、一覧から作った引ける名前を返す。通常モード（normal mode）では `SKILL` も加える。制限モード（restricted mode）では加えない（`SKILL.md` をシステムプロンプトに全文入れるため）。道具（tool）の定義は、一覧に依らない固定の文とする（[道具](../01-agent/01-03-tools.md)の「benitoite_explain と benitoite_reference」）。

【決定】`benitoite_explain` の道具（tool）は、診断のコード（`E0405` など）を受け取り、`references/diagnostics.md` の、そのコードの見出し（`## E0405`）から次の見出しの前までを返す。理由: `diagnostics.md` は約 140 KB（`v0.0.15` の 141,390 バイト）あり、全体を文脈に入れるとトークンを浪費する。コードごとの節だけを返せば足りる。

### 処理系への要望

試作で見つけた、処理系に欲しい機能は、Benitoite の作業ツリーを変えずに、本節と未決事項に書く。Benitoite の docs/todo に項目を足すかは、設計者が決める。

【決定】2026-10-16 に、次の機能を、Benitoite の `v0.0.7` で処理系に加える候補として設計者に示した。同日の外部のレビューを受けて、優先の順と内容を改め、6 を加え、設計者が承認した。2026-10-17 に、`v0.0.6` の変更を踏まえて依頼の文面を改め、設計者が処理系の側に依頼した。処理系の側で扱い、同日に公開した `v0.0.7` で 1〜6 をすべて加えた（CHANGELOG の 0.0.7 の「Harness interfaces」）。番号は依頼のときの優先の順である。

| 番号 | 依頼した機能 | `v0.0.7` で加わった形 | 未決事項 |
|---|---|---|---|
| 1 | 実行せずに `main` を検査し、`IO.All` を開いたエフェクトの集合と `Process.shell` の参照の有無を機械で読める形で出力する | `check --report=json`（`checkReport`）。エフェクトは宣言の上限。シェルの参照は検査したプログラム全体での式の参照で、到達性を見ない | 実装済み |
| 2 | テストの対象を、テストを実行せずに検査し、テストの関数とそのエフェクトを出力する。対象の選び方は `test` の実行と同じ処理を使う | `test --check --report=json`（`testCheckReport`） | 実装済み |
| 3 | `run` と `test` に許すエフェクトの集合を渡し、検査したエフェクトが収まらなければ実行せずに終わる | `--allow-effects`。収まらなければ `E0512`、終了状態 2。照合した同じ検査済みのプログラムを実行する。`test` は全対象の準備が済むまでテストを始めない | 実装済み |
| 4 | `--version` に、ビルドを区別する情報と、機械で読める出力の形式の版を加える | `--version=json`（`build`・`formats`）。`build.dirty` は自動では集めない | 実装済み |
| 5 | `Process.Command` の `environment` で、ローダに働く環境変数を設定させない | `DYLD_`・`LD_` で始まる名前を、大文字と小文字を区別せずに拒む。親から受け継いだ環境変数は変えない | 実装済み |
| 6 | 同梱の Skill の文書を、インストールの先に書かずに標準出力に書く | `skill list`・`skill show`（`--format=json` で長さと SHA-256 を添える） | 実装済み |

【方針】2026-11-02 に、次の機能を処理系への要望に加えた。2026-11-03 に、設計者が処理系の側へ依頼し、処理系の側の項目 R1〜R5 に加えられた（2026-11-05 に、オーケストレータが処理系の側の一覧を読んで確かめた。番号の対応は、公開しない要望の文書の「番号の対応」にある）。その後、R1〜R5 は、ハーネス（harness）の側の項目とともに台帳へまとめた。台帳では、R1 が（docs/todo の TODO-494）、R2 が（docs/todo の TODO-495）、R3 が（docs/todo の TODO-496）、R4 が（docs/todo の TODO-497）、R5 が（docs/todo の TODO-498）であり、いずれも開いている。2026-11-02 の 7（R1）は処理系の `v0.0.15` で済んだが、台帳の項目は閉じていない。

| 番号 | 欲しい機能 | 理由 | 未決事項 |
|---|---|---|---|
| 7 | `Http.Connect` の通信を、`benitoiteh` が示すプロキシ（`CONNECT` と平文の HTTP の絶対形）に通す指定。たとえば、実行のオプションか、`benitoiteh` が設定する環境変数に従う形 | 処理系は `v0.0.15` で、`run` と実行する `test` の `--http-proxy=<URL>`（印 `httpProxy`）として受ける。すべての HTTP クライアントの接続がこのプロキシを通り、平文の `http` も `CONNECT host:80` で通す（絶対形の要求は作らない）。`CONNECT` に 200 以外が返ったときと、プロキシが宛先に届かないときは、`Result.Error(NetworkError)` の `NetworkErrorKind.Other` に ureq の理由を入れ、応答の本文を返さない。プロキシへの接続の失敗は直接の接続へ切り替えない。`Http.Listen` には効かない。要望の原文から外れたのは、平文の HTTP に絶対形を使わない点と、拒否の応答の本文を返さない点の二つである。理由: 制限モード（restricted mode）の `Http.Connect` を、通常モード（normal mode）と同じ中継で、許したドメインにだけ届けるため（[OS のサンドボックス](../03-safety/03-02-sandbox.md)の「通信の中継」）。`v0.0.14` の HTTP のクライアントは `.proxy(None)` でプロキシを使わなかった。 | （docs/todo の TODO-494） |

【方針】2026-11-03 に、上の二つの表のうち、まだ実現していなかったもの（2026-11-02 の 7 と、2026-10-18 の 7〜9）と（docs/todo の TODO-498）の相談を、処理系の側が単独で読める要望の文書にまとめた（Benitoite の処理系への要望。依頼の文面は公開しない。番号は R1〜R5 に付け直した）。設計者は、次の次の版（`v0.0.15`）での実現を検討した。2026-11-02 の 7 と 2026-10-18 の 8 は、処理系の `v0.0.15` で済んだ。2026-10-18 の 7 と 9、（docs/todo の TODO-498）の相談は残っている。依頼の文面と採る範囲は設計者が決める。

1 と 2 の報告は、依頼のときに共通に求めた欄（出力の形式の版、結果の分類と完全さ、検査の対象、読み込んだソースの一覧と内容のハッシュ、既存の形の診断）をすべて持つ。

各機能の補足は次のとおりである。

- 3 は、実行時の権限制御ではない。処理系が実行の前に行う静的な検査の結果と、渡された集合を比べるだけである。同じ `File.Write` のまま書く先が変わること、同じ `Process.Run` のまま起動するコマンドが変わることは拒まない（Inspecting before execution）。3 があっても、OS のサンドボックス（OS sandbox）は外さない。
- 5 は、`Command.environment` に明示した名前だけを拒む。親から受け継いだ環境変数と、`Process.Run` で許したコマンド（`env` など）が子に設定する変数は対象の外である（CHANGELOG の 0.0.7）。書ける場所（writable roots）のライブラリを読み込ませる道は、引き続き OS のサンドボックス（OS sandbox。[OS のサンドボックス](../03-safety/03-02-sandbox.md)の「制限モードの方針」）が塞ぐ。5 は、外部コマンドに渡す環境変数の扱いを検討する項目（docs/todo の TODO-058）と関係する。
- 4 の `build` は実行ファイルの自己申告であり、同じ実行ファイルであることの証明にならない。
- 次のものは、`v0.0.6` の時点で処理系がすでに満たしていたので、依頼に含めなかった。Linux 向けのリリースの実行ファイルが静的にリンクされていること（[導入の手順](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/reference/install.md)）、`--diagnostics=json`、`SIGINT` で資源を解放して終わること。

【方針】2026-10-18 に試作の作業の準備で見つけた次のものを、Benitoite の `v0.0.8` で処理系に求める候補とする。依頼するかと、依頼の文面は、設計者が決める。

| 番号 | 求めるもの | 理由 | 未決事項 |
|---|---|---|---|
| 7 | 一つのファイルを検査するときに、取り込みを解く根を指定する方法。または、ディレクトリを検査するときに、入口の間でモジュールの検査を共有する方法 | 根を指定する方法は、処理系が加えた `--root`（印 `importRoot`）で満たされ、書いた後の検査（check after write）は書いたファイルだけを検査するようになった（[道具](../01-agent/01-03-tools.md)の「書いた後の検査（制限モード）」）。以前は書いた後の検査（check after write）がプロジェクトの全体を検査していたので、時間が入口の数に比例し、約 150 の入口で 1 秒を超えた。入口の間でモジュールの検査を共有する方法は残っており、共有できれば全体の検査が速くなる。共有する形なら、入口ごとに繰り返される診断も減ると見込む | （docs/todo の TODO-496） |
| 8 | 下のディレクトリにある入口が取り込んだモジュールの表示のパスを、`<入口のディレクトリ>/<モジュールのパス>` でなく、モジュールの本当のパスにすること（診断の `file`、報告の `sources` の `displayPath`、`edits` の `file`） | 処理系は `v0.0.15` で、印 `sourcePaths` を `--version=json` の `formats` に持つ版として、根の下のモジュールの表示のパスを実のパスで報告し、同じモジュールは同じ表示のパスにする。診断の `file`、報告の `sources` の `displayPath`、`edits` の `file` の三つに当たる。誤ったパスは実在しないファイルを指すので、LLM が直す先を誤り、確認の記録の表示用のパスも誤る。`benitoiteh` は同じ診断を一つにまとめる（前述の「終了状態と診断の受け渡し」）。 | （docs/todo の TODO-495） |
| 9 | 秘密を伏せ字で読む標準の関数と、それを表すエフェクト（例えば `Console.ReadSecret`）。入力は、処理系の外（`benitoiteh` などの仲介）から渡せる形にする | 実行の前の確認（pre-run confirmation）で、スクリプトが秘密の入力を求めることを示せる。秘密を LLM に通さずにスクリプトへ渡せる（[秘密の入力](../03-safety/03-04-secrets.md)の「段 3: Benitoite のスクリプトで秘密を受け取る」。2026-10-19 に設計者が方向を承認した。求めるのは段 2 を作った後） | （docs/todo の TODO-497） |
