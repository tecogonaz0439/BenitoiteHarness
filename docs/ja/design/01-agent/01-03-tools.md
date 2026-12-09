# 道具

> この文書は、[英語版](../../../design/01-agent/01-03-tools.md)（`docs/design/01-agent/01-03-tools.md`）の日本語の訳である。訳の元: 英語版 `docs/design/01-agent/01-03-tools.md`（blob `5f0153b0836ac1f4626fbcf9138bd4e8fa4e1003`）。英語版を正とし、食い違うときは英語版に従う。

- 状態: 確定
- 未決事項: （docs/todo の TODO-399）、（docs/todo の TODO-400）、（docs/todo の TODO-401）、（docs/todo の TODO-488）、（docs/todo の TODO-489）

## 目的と範囲

本章は、`benitoiteh` が LLM に与える道具（tool）を定める。対象は、道具（tool）の定義の共通の規則、モードごとの道具（tool）の一覧、各道具（tool）の引数と結果と誤り、出力の切り詰め（output truncation）、読まないファイル（files not read）である。道具（tool）の呼び出し（tool call）を実行する順序と並べ方は[エージェントのループ](01-01-agent-loop.md)で、確認（confirmation）が要る道具（tool）の確認の手順は[利用者の確認](../03-safety/03-03-approval.md)で定める。

## 前提

- モードの定義と、モードごとの書き込みの範囲は[モード](01-02-modes.md)で定める。
- Benitoite の事前検討（pre-study）は、エージェントハーネス（agent harness）の道具（tool）を `create_project`・`write_script`・`run_scratch`・`check`・`explain`・`read_reference`・`list_files`・`read_file`・`run`・`web_fetch`・`test`・`ask_user` と git の道具（tool）と定めた（ADR 0344 の決定 4、ADR 0348）。本章は、この一覧を制限モード（restricted mode）の道具（tool）の元にし、名前と形を後述の「道具の形の選び方」で改める。
- 参考にしたハーネス（harness）の道具（tool）の形と制限の値は、[先行事例](../08-appendix/08-01-prior-art.md)にまとめた。

## 仕様

### 道具の形の選び方

【決定】道具（tool）の名前、引数の名前、結果の書き方は、主な LLM が学習で見慣れている形に揃える。ファイルの読み取りは `read`（`path`・`offset`・`limit`）、置き換えによる編集は `edit`（`old_string`・`new_string`）、シェルは `bash`（`command`）とする。理由: DeepSeek Harness は、モデルの学習に使った道具（tool）の形（Claude の SWE の形）に合わせた最小の構成で評価の結果を出しており、設計の記録でもその形を「学習の時の約束」と呼んでいる（[先行事例](../08-appendix/08-01-prior-art.md)）。見慣れない形の道具（tool）は、引数の誤りと呼び方の迷いを増やす。

Benitoite に固有の道具（tool）だけは新しい形になる。名前に `benitoite_` を付け、同梱の Agent Skill が使う `benitoite` のコマンドと一対一に対応させる（`benitoite check` に対して `benitoite_check`）。理由: Skill の文書は `benitoite` のコマンドを打つ前提で書いてあり、名前が対応していれば、システムプロンプトに置く対応の説明が短くて済む（[文脈の管理](01-04-context.md)の「システムプロンプトの構成」）。

Benitoite の事前検討（pre-study）は、LLM に見せる道具（tool）の形を、サーバモードの MCP の道具（tool）と揃えると定めた（ADR 0346）。サーバモードの MCP の道具（tool）はまだ定まっていないので、試作では揃える相手がない。マージを決めるときに見直す（docs/todo の TODO-401）。

### 道具の定義の共通の規則

【決定】

- 道具（tool）の引数は JSON Schema で定義する。提供者（provider）が厳密な形の生成（Anthropic の strict、OpenAI の strict など）を持つときは使う。
- 各道具（tool）は、システムプロンプト（system prompt）の道具（tool）の一覧に載せる一行の説明と、使い方の規則を持つ。使い方の規則は短く保ち、安全や誤用に関わる規則がある道具（tool）は 6 行までとする。システムプロンプトは、そのモードで有効な道具（tool）の行と規則だけを集めて作る。理由: Pi は道具（tool）ごとに説明と規則を持たせて集めており、無効な道具（tool。制限モード（restricted mode）のシェル）についての助言がプロンプトに残らない（[先行事例](../08-appendix/08-01-prior-art.md)）。
- 引数の修復を行う。配列やオブジェクトの欄に JSON の文字列が来たときは、文字列を JSON として読んで使う。理由: 一部のモデルは配列の引数を JSON の文字列にして送ることが、Pi のソースのコメントに記録されている。
- 道具（tool）の失敗は、セッションを止めず、誤りの印を付けた結果として LLM に返す。誤りの文は、次に何をすればよいかを含める（「ファイルを読んでいないので、`read` で読んでから再び呼ぶ」など）。
- パスは、プロジェクトのディレクトリ（project directory）からの相対のパスか、絶対のパスで受け取る。シンボリックリンクを解いた実のパスで、モードの読み書きの範囲に入るかを判定する。まだないファイルは、親のディレクトリの実のパスで判定する。範囲の外なら誤りを返す。理由: `..` やシンボリックリンクで範囲の外を指すパスを、字面の判定で通さないためである。
- 主のプロセスが範囲を限って行うファイルの操作（制限モード（restricted mode）の読み取り、書く道具（tool）、診断に添える行の読み取り、巻き戻し（rewind）の書き戻しと削除、一時的なスクリプト（scratch script）の書き込み、`create_project`）は、範囲の根のディレクトリを開いて保持した記述子から相対に開き、途中の要素を含めて範囲の外へ出ない形で開く。Linux では `openat2` の `RESOLVE_BENEATH` を使う。`RESOLVE_BENEATH` の解決が `..` を含むとき、ほかのプロセスの名前の変更と重なると、カーネルは範囲の外へ出ないことを確かめられず `EAGAIN` を返す（man-pages の openat2(2) の ERRORS「The caller may choose to retry the openat2() call.」。2026-10-20 に読んだ）。【決定】このときは、同じ引数で 8 回まで開き直し、それでも `EAGAIN` なら誤りとする。理由: 2026-10-20 の検査では、Linux のコンテナでほかのテストと並べて走らせたときに、範囲の中を指す相対のシンボリックリンク（`../` を含む）を開く操作が、まれに読めない誤りになった。開き直しても範囲の判定は毎回カーネルが行うので、範囲の外へ出る道は増えない。macOS では、`openat` に `O_RESOLVE_BENEATH` を付ける。2026-10-17 に、手元の macOS 27.0.1 で、この印を付けた `openat` が、範囲の中を指す相対のシンボリックリンクを途中の要素でも最後の要素でも辿り、範囲の外を指すリンク、`..` で外へ出るパス、絶対のパスのリンクを `ENOTCAPABLE` で拒むことを確かめた（SDK の `sys/fcntl.h` と `man 2 open`）。書く先の判定には、ハードリンクが二つ以上あると開かない `O_UNIQUE` も使う。この二つの印が使える最も古い macOS の版は、手元の資料では分からなかった。印を知らない版の OS は印を黙って無視しうるので、`benitoiteh` は起動のときに、`..` で外へ出るパスとハードリンクが二つのファイルを一時ディレクトリ（session temp directory）に作って開き、どちらも拒まれることを確かめ、拒まれなければ起動しない。理由: 実のパスを判定してから開くまでの間に、途中のディレクトリをシンボリックリンクに差し替えられると、判定と違う場所を開く。差し替えうるのは、前の実行で残ったプロセスや、プロジェクトの外のプロセスである。
- 範囲の中のファイルを開くときは、ファイルの種類を確かめる前の開き方も含めて、待たない形（`O_NONBLOCK`）で開く。理由: 名前付きのパイプを待つ形で開くと、相手が開くまで止まる。2026-10-17 に、macOS 27.0.1 の `O_EVTONLY` の開き方も名前付きのパイプの相手を待つことを確かめた。
- 主のプロセスが自分のデータ（セッションの記録、`spill/`、巻き戻し（rewind）の記録）を読み書きする処理は、上の道具（tool）の操作と分けて、データのディレクトリの中だけを扱う部分にまとめる。理由: 道具（tool）の範囲の規則と、`benitoiteh` 自身のデータの例外を一つの関数に混ぜると、例外が道具（tool）の操作に漏れうる。
- 書く道具（tool。`write`・`edit`）は、後述の「書く道具のパスの規則」にも従う。
- 各道具（tool）は、並べて実行してよいか（並行の可否）の印を持つ。印の使い方は[エージェントのループ](01-01-agent-loop.md)の「道具の実行」で定める。

### モードごとの道具の一覧

| 道具（tool） | 内容 | 制限モード（restricted mode） | 通常モード（normal mode） | 並行の可否 | 確認 |
|---|---|---|---|---|---|
| `read` | ファイルを読む | ○（プロジェクトの下、一時ディレクトリ（session temp directory）、`spill/`） | ○ | 可 | 要らない |
| `glob` | パターンに合うファイルの一覧 | ○（プロジェクトの下） | ○ | 可 | 要らない |
| `grep` | ファイルの中を正規表現で探す | ○（プロジェクトの下） | ○ | 可 | 要らない |
| `write` | ファイルを作る・置き換える | ○（`.bnt` だけ） | ○ | 不可 | 要らない（差分を示す） |
| `edit` | 文字列を置き換えて直す | ○（`.bnt` だけ） | ○ | 不可 | 要らない（差分を示す） |
| `bash` | シェルのコマンドを実行する | × | ○ | 不可 | 承認の方針（approval policy）に従う |
| `benitoite_check` | スクリプトを検査する | ○ | ○ | 可 | 要らない |
| `benitoite_run` | スクリプトを実行する | ○ | × | 不可 | 実行の前の確認（pre-run confirmation） |
| `benitoite_test` | テストを実行する | ○ | × | 不可 | 実行の前の確認（pre-run confirmation） |
| `benitoite_scratch` | 一時的なスクリプト（scratch script）を書いて検査し実行する | ○ | × | 不可 | 範囲を超えるときに確認 |
| `benitoite_package_update` | `benitoite package update` で依存の記録を更新する | ○ | × | 不可 | 書くたびに要る |
| `benitoite_explain` | 診断のコードの説明を返す | ○ | ○ | 可 | 要らない |
| `benitoite_reference` | 同梱の Skill の参照の文書を返す | ○ | ○ | 可 | 要らない |
| `create_project` | 新しいプロジェクトのディレクトリ（project directory）を作る | ○ | × | 不可 | 要る |
| `web_fetch` | URL の内容を取得して本文を返す | ○ | ○ | 不可 | 一覧にないドメインは要る |
| `update_plan` | 計画を書く | ○（評価用の切り替え（evaluation switch）のときだけ） | ○（評価用の切り替え（evaluation switch）のときだけ） | 不可 | 要らない |

通常モード（normal mode）で `benitoite_run` と `benitoite_test` を持たないのは、`bash` で `benitoite run` を打てば足り、二つの経路を持たせると LLM がどちらを使うかで迷うからである。通常モード（normal mode）の処理系の実行は、ほかのコマンドと同じく承認の方針（approval policy）に従う。

【方針】次のものは道具（tool）にしない。

- `ask_user`（事前検討の ADR 0344 の決定 4 にある）。LLM は質問を応答の文に書いて番（turn）を終えれば、利用者に尋ねられる。理由: 道具（tool）を一つ減らせる。非対話（non-interactive）では尋ねる相手がいないので、道具（tool）があっても誤りを返すことになる。
- git の道具（tool。ADR 0348 の決定 3〜6）。試作では、巻き戻し（rewind。[セッション](01-05-sessions.md)の「巻き戻し」）だけを作り、git の道具（tool）は後で加えるかを決める（docs/todo の TODO-399）。通常モード（normal mode）では `bash` で git を使える。
- 計画を書く道具（tool。Codex CLI の `update_plan`、DeepSeek Harness の `todo_write` に当たるもの）。加えるかは評価で決める（docs/todo の TODO-400）。評価のために、利用者の設定で加えられる（後述の「update_plan」）。

### read

```json
{ "path": "string", "offset": "integer (1-based line, optional)", "limit": "integer (lines, optional)" }
```

- テキストのファイルを、各行の先頭に行の番号と区切りのタブを付けて返す（`cat -n` の形）。理由: Benitoite の診断（diagnostic）は行の番号で位置を示すので、読んだ内容と診断を突き合わせやすい。2026-10-20 の比較では、両条件とも 30/30 が成功し、行の番号を外すと検査と修正の合計とトークンの量の合計が増えた（[評価の結果と記録](../07-quality/07-02-evaluation.md#評価で決める選択肢)）。各課題 3 回では差がばらつきの範囲かは言えない。【決定】結果を受けて、設計者が既定（行の番号を付ける）のまま決めた（2026-11-03）。【方針】評価のために、利用者の設定の `read.line_numbers = false` で行の番号を付けない形に切り替えられる（既定は `true`）。切り替えたときは、道具（tool）の説明の文を、行の番号に触れない文に替える（道具（tool）の定義のハッシュも変わる）。続きの印と切り詰めの印は、どちらの形でも同じ文とする。行の番号を付けない形では、ファイルの中の印と同じ形の行と、`benitoiteh` が付けた印を区別できない。評価のためだけの形なので、そのままとする。
- 一度に返すのは 2,000 行か 50 KiB の先に達した方までとする。続きがあれば、末尾に `[Showing lines A-B of N. Use offset=K to continue.]` を付ける。一行が 2,000 文字を超えるときは、その行を切り詰めて `[line N truncated: M chars. Use grep to find text in this line.]` の印を付ける。理由: 行の番号で続きを指す `offset` では、同じ行の残りを読めない。制限モード（restricted mode）にはシェルがないので、`grep` で行の中の位置を探して読めるようにする（後述の `grep`）。
- `offset` がファイルの行の数を超えたら、誤り `Offset X is beyond end of file (N lines total).` を返す。空のファイルで `offset` が 1 のときは、誤りにせず空の結果を返す。
- 読んだファイルの版（デバイス、inode、大きさ、更新の時刻）をセッションに記録する（後述の「読んでから直す規則」）。
- 【決定】画像のファイルは、後述の「画像のファイルの読み取り」のとおり、使う提供者（provider）が画像の入力を受け付けるときだけ、画像として LLM に渡す（2026-10-19 に設計者が加えると決めた。[ロードマップ](../00-overview/00-03-roadmap.md)）。
- 【決定】読んだ利用者の Agent Skill のディレクトリの中は、プロジェクトの外でも、どちらのモードでも読める（`glob`・`grep` も同じ）。書くことはできない（[文脈の管理](01-04-context.md)の「利用者の Agent Skill」）。
- 【決定】64 MiB を超えるファイルは読まず、`grep` で探すよう示す誤りを返す。読むときは、開いた記述子から塊ごとに読み、メモリに保つ量を返す分に限る。理由: サンドボックスの中のコマンドが作った疎な巨大なファイルで、主のプロセスのメモリを使い尽くさせない。
- 読まないファイル（後述）は誤りを返し、理由として除外の規則に当たることを示す。

### 画像のファイルの読み取り

【決定】`read` は、開いたファイルの先頭のバイトで画像を判定する（拡張子は見ない）。受け付けるのは PNG（動く PNG を除く）、JPEG、GIF（最初の一枚として扱われる）、WebP とする。ほかの画像の形式と、壊れた画像は、今までどおり誤りを返す。

- 使う提供者（provider）の機能の表の `image_input`（[提供者の層](../02-providers/02-01-provider-layer.md)の「提供者ごとの機能の表」）が偽なら、`The current provider does not accept images; this file cannot be shown.` の形の誤りを返す。
- 【決定】一枚の大きさは 3.75 MiB（base64 にして 5 MB）まで、縦と横はどちらも 2,000 画素までとする。画素の数は、まず画像を解かずに、形式ごとの見出しから読む。理由: Anthropic の API は、一つの要求の画像が 20 枚を超えると一枚ごとの寸法の上限を厳しくし、両辺 2,000 画素以下を勧める。base64 で 5 MB は、同じ API の別の基盤（Bedrock、Google Cloud）の一枚の上限である（2026-10-19 に Anthropic の Vision の文書で確かめた）。
- 【決定】PNG と JPEG は、上限を超えるときに縮める（2026-10-19 に設計者が決めた）。GIF と WebP は縮めず、上限を超えたら、大きさと上限を示す誤りを返す。縮め方は次のとおりとする。
  - 見出しの画素の数（幅 × 高さ）が 4,000 万を超えるもの、ファイルが 64 MiB を超えるものは、解かずに誤りを返す。解き手には、メタデータ（PNG の ICC の情報やテキストの塊）と行のバッファの確保の上限 16 MiB を掛ける。解いた画素の大きさが 160,000,000 バイト（4,000 万画素の 8 ビットの RGBA）を超えるもの（2,000 万画素を超える 16 ビットの RGBA の画像など）も、解かずに誤りを返す。理由: 解いた画像はメモリーを画素の数に比例して使う（6,016×6,016 の JPEG を解いて縮めたときの最大の常駐の大きさは約 339 MB だった。[画像を縮めたときの測定](../../../plan/results/P5-11-image-resize-size.md)）。確保の上限を 512 MiB とした最初の実装は、セキュリティのレビューで、1 MB に満たない PNG で約 1.1 GB を使った（ICC の情報の展開と、16 ビットの画素）。上限を掛けた後も、一枚を縮めるのに、ファイルの写し（最大 64 MiB。JPEG は解き手がもう一つ写す）、解いた画素（最大 160 MB）、漸進の JPEG の係数（画素 × 成分 × 2 バイト。4,000 万画素で約 240 MB）、縮める途中の画素（約 200 MB）を合わせて使う。2026-10-19 の再レビューの測定（macOS）では、普通の 6,000×4,000 の画像で約 210〜220 MB、上限に近い画像で約 380 MB、細工した JPEG（付随の情報の塊を数百万並べたもの、4 成分の漸進の JPEG）で最大約 1.03 GB だった。このため、後述のとおり補助のプロセス（sandbox helper）で解く。
  - 解いて、縦横の比を保って両辺 2,000 画素以下に縮め、解き手が向きの情報（JPEG の EXIF、PNG の `eXIf` の Orientation）を返せば向きを直す（縮めてから直すと、直す処理が写す画像が小さい）。透明の部分を持つ画像は PNG、持たない画像は JPEG（品質 80）にする。それでも 3.75 MiB を超えるときは、JPEG の品質を 60、40 と下げ、PNG は JPEG にできないので誤りを返す。
  - 送る画像（`objects/` に置く中身と、記録の MIME の型・寸法・バイト数）は、縮めた後のものとする。道具（tool）の結果の文には、元の寸法（ファイルの見出しの寸法。向きを直す前）も示す（例: `Read image file image/jpeg (2000x1250, 412345 bytes; resized from 3200x2000)`）。読んだファイルの版の記録は、元のファイルに対して行う。
  - 理由: 縦か横が 2,000 画素を超える画像（Retina の画面のスクリーンショットなど）を読めないと使い勝手が悪い。調べたハーネス（harness。Codex CLI、OpenCode、Pi、Claude Code）は、どれも縮める。PNG と JPEG に限ると、実行ファイルは約 298 KB（6.0%）大きくなる（四つの形式なら約 431 KB。同じ測定）。スクリーンショットは PNG、写真は JPEG であることが多い。
  - 【決定】縮める処理は、プロセスの中で一度に一つだけ行う（並べて実行する `read` は、縮める処理の前で待つ。3.75 MiB を超えるファイルは、読む前から待つ）。縮める処理は、待った後、解いた後、縮めた後に取り消しの印を見る。理由: 一枚を縮めるのに数百 MB を使いうる（ファイルの写し、解いた画素、縮める途中の画素）ので、並べて実行する道具（tool。[エージェントのループ](01-01-agent-loop.md)の「道具の実行」。最大 8 つ）で同時に縮めると、使うメモリーが倍になる（始める前の点検）。
  - 【決定】縮める処理（解く、縮める、向きを直す、符号化する）は、主のプロセスでは行わず、`benitoiteh` 自身を補助のプロセス（sandbox helper。`benitoiteh __image`）として、OS のサンドボックス（OS sandbox）の中で起動して行う（2026-10-19 に設計者が決めた）。理由: 解き手は信頼しないファイルの中身を解く。使うクレート（`image` と、その PNG・JPEG の解き手）は Rust で書かれているが、中には `unsafe` を使う箇所があり、panic すれば release のビルドは `panic = "abort"` でプロセスが終わる。細工したファイルで 1 GB 前後のメモリーも使わせられる。補助のプロセス（sandbox helper）で解けば、解き手の異常終了とメモリーの誤りが主のプロセス（会話と記録を持つ）を巻き込まず、サンドボックスで利用者のファイルと通信から切り離せる。調べたハーネス（harness）は、本体のプロセスの中で解く（Codex CLI。openai/codex のコミット `89461ea`、`codex-rs/utils/image/src/lib.rs`）か、WASM で解く（Pi は Node の別のスレッドの中、OpenCode は本体のプロセスの中。どちらも Photon）。別のプロセスとサンドボックスで隔てるものは見当たらなかった。
    - **受け渡し**: 主のプロセスは、版を確かめて読んだファイルの中身（64 MiB まで）を補助の標準入力に書き、引数で形式（`png` か `jpeg`）と見出しの寸法を渡す。補助は、結果の MIME の型・寸法・元の寸法を一行の JSON で、続けて符号化した中身を標準出力に書く。主のプロセスは補助を信頼せず、標準出力を 3.75 MiB と見出しの分までしか読まず、受け取った中身に、読んだ画像と同じ判定と見出しの読み取り（再開の確かめ直しと同じ）を掛け、通らなければ壊れた画像の誤りとする。
    - **サンドボックス（sandbox）**: 通信を許さず、書ける場所（writable roots）を持たせず（2026-10-19 のレビューで改めた。理由: 書ける場所（writable roots）があると、乗っ取られた補助が深い入れ子のディレクトリなどを作り、後始末で主のプロセスを止めうる）、読める場所と起動できるプログラムは補助の起動に要るもの（`benitoiteh` の実行ファイルと OS のライブラリ）だけとする。補助は、子のプロセスを作れず（`fork` を許さず、`RLIMIT_NPROC` を 0 にする）、ファイルを書けず（`RLIMIT_FSIZE` を 0 にする）、コアのダンプを残さない（`RLIMIT_CORE` を 0 にする。解いた画素が残りうるため）。Linux では、子プロセスと同じ三つの仕組み（[OS のサンドボックス](../03-safety/03-02-sandbox.md)の「サンドボックスの掛け方」）を使う。【決定】Linux では、補助は解く前に、自分に seccomp の絞りを加え、プロセスを作る呼び出し（`clone`・`clone3`。x86_64 では `fork`・`vfork` も）とプログラムを起動する呼び出し（`execve`・`execveat`）を `EPERM` で拒む（2026-10-20 の点検で加えた）。理由: Linux のカーネルは、実の利用者の ID が root のプロセスと、`CAP_SYS_RESOURCE` か `CAP_SYS_ADMIN` を持つプロセスには `RLIMIT_NPROC` を強制しない（torvalds/linux の `v6.18` の `kernel/fork.c` の `copy_process`）。root で動かした `benitoiteh`（コンテナの中など）では、0 にした上限で子のプロセスを止められない。補助はスレッドを作らないので、`clone` を拒んでも動く。サンドボックスを掛けられないとき（Linux で bubblewrap がないときなど）は、縮めずに、大きさか寸法の上限の誤りを返す（縮めずに済む画像は今までどおり読める）。
    - **上限**: 補助の中でも、上の上限（4,000 万画素、確保の上限 16 MiB、解いた画素 160 MB）を掛ける。Linux では、補助は自分にメモリーの上限（`RLIMIT_AS` を 1 GiB）を掛ける。macOS では、意味のある上限を掛けられない（2026-10-19 に確かめた。どのプロセスも共有の領域などで仮想の大きさが約 466 GiB あり、`RLIMIT_AS`・`RLIMIT_DATA`・`RLIMIT_RSS` は 512 GiB より小さい値を拒まれる）。このため macOS では、補助の中の上限（4,000 万画素・解いた画素 160 MB・解き手ごとの確保 16 MiB・64 MiB 入力・出力 3.75 MiB（見出しを除く）・Seatbelt）と時間の上限だけで抑える（細工したファイルで一時的に大きなメモリーを使いうるが、使うのは補助であり終われば返る。2026-11-16 に設計者が承認し、主のプロセスによる外部の RSS 監視は足さず現行のままとした）。主のプロセスは補助の実行を 30 秒で打ち切り、取り消しのときも補助を止める。補助が誤りで終わったか、合図で終わったときは、壊れた画像の誤りを返す。
    - **一度に一つ**: 上の「一度に一つ」は、補助を起動して終わるまでの区間に掛ける。
  - **崩した入力の確かめ**: PNG と JPEG の解き手（`image`、`png`、`zune-jpeg`）に崩した入力を流す試し（2026-11-16 に release 版 20,000 件で panic 0・ピーク保持 1.67 MiB・単一最大確保 0.96 MiB、本物の `benitoiteh __image` 605 件で異常終了 0 を確認）を行い、代表例を統合テスト（`tests/image_helper.rs`）へ移して閉じた。補助のプロセス（sandbox helper）とサンドボックスで隔てた後も、解き手の誤りで縮めた結果が壊れうることは残る（主のプロセスの確かめで防ぐ）。
- 道具（tool）の結果は、`Read image file <MIME の型> (<幅>x<高さ>, <バイト数> bytes)` の一行の文と、画像の中身とする。画像の中身を共通の形（common model）でどう表し、提供者（provider）ごとにどう送るかは、[提供者の層](../02-providers/02-01-provider-layer.md)の「画像の受け渡し」で定める。
- `offset` と `limit` は、画像では使わない（指定されたら誤りを返す）。
- 読んだファイルの版の記録（読んでから直す規則）と、読まないファイルの規則と、64 MiB の上限は、ほかのファイルと同じに掛かる。
- 制限モード（restricted mode）でも、通常モード（normal mode）でも、同じに扱う。
- 【決定】`read` の道具（tool）の説明に、PNG・JPEG・GIF・WebP の画像は、使う提供者（provider）が受け付けるときに画像として示すことを一文で書く（2026-10-19 に設計者が決めた）。説明は `image_input` によらず同じとする。理由: 説明を `image_input` で変えると、道具（tool）の定義の値が提供者（provider）ごとに変わり、説明の写しと期待の写しが倍になる。受け付けない提供者（provider）では、読もうとしたときの誤りの文で伝わる。

### glob

```json
{ "pattern": "string (glob)", "path": "string (optional)" }
```

- `path`（既定はプロジェクトのディレクトリ（project directory））の下で、パターンに合うファイルを返す。`.gitignore` の規則と、読まないファイルの規則に当たるものは返さない。
- 更新の時刻の新しい順に、最大 500 件を返す。超えたら件数を示す。
- 【決定】`glob` と `grep` の辿り方は、巻き戻し（rewind）の記録と同じく、シンボリックリンクを辿らず、`.gitignore` を待たない形で、通常のファイルで 1 MiB 以下のものだけを読む（[セッション](01-05-sessions.md)の「巻き戻し」の「辿り方」）。読めない `.gitignore` はないものとして扱い、読まなかったことを結果の末尾に一行で示す。不正な行は飛ばして残りの行を使う。`path` がプロジェクトの下のディレクトリのときは、プロジェクトの根からそのディレクトリまでの各ディレクトリの `.gitignore` も当てる（プロジェクトより上は読まない）。`path` に名指ししたファイルは `.gitignore` の判定にかけない。辿る項目は 20 万まで、時間は 10 秒まで（`grep` がファイルを読む時間を含む）とし、超えたら、そこまでの結果を返して、打ち切ったことを末尾に一行で示す。読めないディレクトリは飛ばして続ける。理由: サンドボックスの中のコマンドが `.gitignore` を `/dev/zero` へのリンクや名前付きのパイプにして、主のプロセスを止めることを防ぐ。

### grep

```json
{ "pattern": "string (regex)", "path": "string (optional)", "glob": "string (optional)",
  "ignore_case": "boolean (optional)", "context": "integer (optional)", "files_only": "boolean (optional)" }
```

- `path` の下のファイルの各行を正規表現で探し、`パス:行:内容` の形で返す。`.gitignore` と読まないファイルの規則に従い、バイナリのファイル（先頭の 8 KiB に NUL を含む）を飛ばす。【決定】64 MiB を超えるファイルは読まずに飛ばし、飛ばしたことを結果の末尾に示す。ファイルは開いた記述子から塊ごとに読む。
- 最大 100 件、または 50 KiB までとする。一行が 500 文字を超えるときは、行の先頭ではなく、最初に合った位置の前後の 500 文字を示し、示した範囲の文字の位置を添える。理由: 長い一行（縮めた JSON、一行のログ）の途中で合った箇所を、シェルを使わずに読めるようにする。
- 外部のプログラム（`rg`）を起動せず、`benitoiteh` の中で探す。理由: 制限モード（restricted mode）は外部のプログラムを起動しない。Pi は `rg` と `fd` を実行時に GitHub から取ってくるが、試作は依存（dependency）のクレート（crate）で同じことを行う（[クレートの構成](../06-impl/06-01-crate-structure.md)）。

### write

```json
{ "path": "string", "content": "string" }
```

- ファイルを作るか、置き換える。親のディレクトリがなければ作る（書ける範囲の中に限る）。
- 制限モード（restricted mode）では、拡張子が `.bnt` のファイルだけを書ける。それ以外は誤りを返す。
- すでにあるファイルを置き換えるときは、後述の「読んでから直す規則」に従う。
- LLM には `Wrote <path> (<N> lines).` だけを返し、差分は利用者の画面（screen）に示す。

### edit

```json
{ "path": "string", "old_string": "string", "new_string": "string", "replace_all": "boolean (optional)" }
```

- `old_string` をファイルの中で探し、`new_string` に置き換える。`replace_all` が真でなければ、`old_string` はファイルの中で一つだけ現れなければならない。
- 照合は、まず字面のまま行う。見つからなければ、改行を LF に揃え、行末の空白を除き、引用符とダッシュの異体を ASCII に寄せた形で照合する。寄せた形で一つだけ見つかれば、その範囲を置き換え、置き換えなかった行は元のバイト列のまま残す。理由: Pi は同じ手順を持ち、LLM が空白や引用符の違いで照合に失敗する場面を減らしている（[先行事例](../08-appendix/08-01-prior-art.md)）。
- ファイルの改行の形（LF か CRLF）と BOM を保つ。
- 誤りの文は Pi の文に倣い、次に何をすればよいかを含める。

| 場合 | 誤りの文 |
|---|---|
| 見つからない | `Could not find old_string in <path>. It must match the file exactly, including whitespace and line breaks. Read the file again if it may have changed.` |
| 複数ある | `Found N occurrences of old_string in <path>. Add surrounding lines to make it unique, or set replace_all to true.` |
| 変化がない | `old_string and new_string are identical. No change was made to <path>.` |
| 空の `old_string` | `old_string must not be empty. Use write to create a file.` |

- 制限モード（restricted mode）では、`.bnt` のファイルだけを直せる。
- 結果と差分の扱いは `write` と同じとする。

### 複数の置き換え

【方針】評価のために、利用者の設定の `edit.multiple = true` で、`edit` を一度に複数の置き換えを受ける形に替えられる（既定は `false`）。プロジェクトの設定ファイル（settings file）では受け付けない。理由: Pi は `edit` をこの形にしており（`earendil-works/pi` の `752019d` の `packages/coding-agent/src/core/tools/edit.ts` と `edit-diff.ts`）、同じファイルの複数の箇所を一つの呼び出しで直せると、番（turn）と失敗が減る見込みがある。効果は測っていないので、既定の形と比べてから採るかを決める（docs/todo の TODO-489）。信頼しないプロジェクトから、LLM に見せる道具（tool）の形を変えさせない。

```json
{ "path": "string", "edits": [{ "old_string": "string", "new_string": "string", "replace_all": "boolean (optional)" }] }
```

- 切り替えたときは、`edit` の引数を `path` と `edits` だけにし、道具（tool）の説明の文を `prompts/tools/edit-multiple.md` の文に替える（道具（tool）の定義のハッシュも変わる）。一つの置き換えの `old_string`・`new_string`・`replace_all` は受け付けない。理由: 二つの形を同時に許すと、LLM がどちらを使うかが揺れ、比べる条件が混ざる。
- 各要素の `old_string` は、前の要素の結果ではなく、元のファイルで照合する。照合の手順（字面、次に寄せた形）、一つだけ現れる規則、`replace_all` は、要素ごとに一つの置き換えと同じに扱う。理由: 前の結果に当てる形では、要素の順で結果が変わり、LLM が予想しにくい。Pi も元のファイルで照合する。
- 要素の範囲が重なれば、どれも置き換えずに誤りとする。範囲が接するだけなら許す。
- どれかの要素が誤りなら、ファイルを書かない。巻き戻し（rewind）の記録も作らない。
- 置き換えて全体が変わらなければ、一つの置き換えと同じ「変化がない」の誤りとする。一部の要素の `old_string` と `new_string` が同じでも、全体が変われば書く（Pi に倣う）。
- 配列を JSON の文字列に包んで送られたら、一度だけ読み直す（文字列の配列の引数と同じ）。
- 誤りの文は、要素の誤りなら `edits[<添字>]: ` に続けて一つの置き換えと同じ文とする。ほかは次のとおりとする。

| 場合 | 誤りの文 |
|---|---|
| 重なる | `edits[A] and edits[B] overlap in <path>. Merge them into one edit or target disjoint regions. No change was made.` |
| 空の `edits` | `edits must contain at least one replacement.` |
| 要素の欄の誤り | `Unknown argument "edits[N].<欄>".` などの、引数の検証の文に要素の位置を加えた文 |

### 書く道具のパスの規則

【決定】`write` と `edit` は、主のプロセス（サンドボックスの外）で書くので、次の規則で書く先を限る。

- 拡張子（制限モード（restricted mode）の `.bnt`）と、守る場所（protected paths）の判定は、要求したパスの字面ではなく、実のパスで行う。
- 書く先の最後の要素がシンボリックリンクであれば、リンクの先がまだなくても拒否する。ファイルを開くときもリンクを辿らない指定（`O_NOFOLLOW`。Linux では親のディレクトリからの相対で開き、範囲の外へ出ない指定）を使う。理由: リポジトリに置かれた `x.bnt -> .git/hooks/pre-commit` のようなリンクに書かせて、範囲の外や守る場所（protected paths）にファイルを作らせる攻撃を防ぐ。
- すでにあるファイルのハードリンクの数が 2 以上であれば拒否する。理由: サンドボックスの中のコマンドが、プロジェクトの外のファイル（`~/.zshrc` など）へのハードリンクをプロジェクトの中に作り、主のプロセスにそれを書き換えさせる道を塞ぐ。2026-10-17 に、サンドボックスの中から、書ける場所（writable roots）の外のファイル、読ませない場所のファイル、守る場所（protected paths。`.git/config`）へのハードリンクを書ける場所（writable roots）の中に作れないことを、macOS 27.0.1 の Seatbelt（`EPERM`）と、x86_64 の Linux 7.2.9 の bubblewrap（マウントの境を越えるので `EXDEV`、読ませないディレクトリの中は `EACCES`）で確かめた。この拒否は、前からあるハードリンクを残すので、書く道具（tool）の拒否はそのまま要る。
- 書くときは、同じディレクトリの一時ファイルに書いてから名前を付け替える。
- 【決定】`.agents` の下（どの深さの `.agents` も、ASCII の大文字と小文字を区別しない。macOS の APFS が `s` に畳む長い s（U+017F）の綴りも `.agents` とみなす。2026-11-04 に macOS の実機で、`.agentſ` が `.agents` として開けることを確かめた）には、どちらのモードでも、書くたびに利用者の確認を受けてから書く（[利用者の確認](../03-safety/03-03-approval.md)の「.agents への書き込み」）。確認の要求には、`.agents` への書き込みであることを事実として載せる。制限モード（restricted mode）でも `.bnt` だけに書けることは変わらず、`.bnt` でないファイルは確認を求める前に拒む。理由: `.agents` のスキルと設定は、次のセッションと、ほかのエージェントハーネス（agent harness）が読み込む。LLM が利用者の知らないうちに書き換えると、プロンプトインジェクションが残り続ける。スキルを作ることは試作の目的の一つなので、拒まずに確認で許す。
- 書ける場所（writable roots）の根の直下の守る名前（`.git`・`.benitoiteh`・`.agents`）がシンボリックリンクなら、その指す先の下に書くことも、その守る場所（protected paths）の下に書くことと同じに扱う。理由: 実のパスはリンクを解いた後なので、`.agents -> tools/agents` のとき `tools/agents/skills/...` は名前の比べでは捕まらない。
- 書ける場所（writable roots）の中の守る場所（protected paths。`.git` と `.benitoiteh`。[OS のサンドボックス](../03-safety/03-02-sandbox.md)の「方針の要素」）の下には、道具（tool）でも書かない。制限モード（restricted mode）では拒否し、通常モード（normal mode）では確認を受ける（`danger-full-access` を除く）。理由: 守る場所（protected paths）をサンドボックスだけで守ると、サンドボックスの外で動く道具（tool）が穴になる。

これらの規則が働くことは、安全の性質のテストで確かめる（[テスト](../07-quality/07-01-testing.md)の「安全の性質のテスト」）。

### 読んでから直す規則

【決定】`write` ですでにあるファイルを置き換えるときと、`edit` で直すときは、そのファイルをセッション（session）の中で `read` で読んでいて（一部でもよい）、読んだ後に変わっていないことを要する。変わったかは、`read` で記録（record）した版（デバイス、inode、大きさ、更新の時刻）と今の版を比べて判定する。`write` と `edit` の後は、書いた後の版を記録し直す。

満たさないときは、`File has not been read in this session. Read it with read, then retry.` か `File changed since it was last read. Read it again, then retry.` を返す。理由: LLM が古い内容を前提に書き換えて、利用者やスクリプトが加えた変更を消すことを防ぐ。DeepSeek Harness が同じ規則を持つ（[先行事例](../08-appendix/08-01-prior-art.md)）。

### 書いた後の検査（制限モード）

【決定】制限モード（restricted mode）では、既定で書いた後の検査（check after write）を行う（2026-10-19 に設計者が決めた）。理由: 評価の比較（`tools/skill-eval/results/2026-10-19-p5-option-comparison.md`）で、検査を止めても成功率は変わらなかったが、LLM が自分で求めた検査と修正の回数（check-fix count）が倍（21 回から 42 回）になり、トークンの量の合計が 8% 増えた。

【決定】制限モード（restricted mode）では、`write` と `edit` で `.bnt` のファイルを書いた後に、`benitoiteh` が `benitoite test --check --diagnostics=json --root=<プロジェクトのディレクトリ> <書いたファイル>` で検査を行い、その結果を道具（tool）の結果に添える（[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「処理系の起動」）。`test --check` は、`main` を要さずに、テストを実行せずに入口を検査し、`main` を持つ入口には `main` の規則も当てる（2026-10-18 に、`v0.0.7` で、`main` に `Assert.Check` を書いた `main.bnt` が `E0415` になることを確かめた）。`--root` は、書いたファイルをプロジェクトの根の下の入口として検査し、根の `package.bnt` の設定と依存を使う（[処理系の CLI の設計書](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/design/06-tooling/06-01-cli.md#specifying-directories-first-release)の「Specifying directories (first release)」の `--root` の段落）。理由: Benitoite の Skill の手順では、書くたびに LLM が `check` を呼ぶので、書くことと検査することが別の往復になる。書いた後に検査して返せば、往復を一回減らせる（2026-10-19 に評価で確かめた）。`--root` を付けずに書いたファイルを直接指定すると、処理系はそのファイルの親のディレクトリを根として取り込みを解く（Inspecting before execution）ので、プロジェクトの根からの名前で別のモジュールを取り込む下のディレクトリのファイルが、正しくても `E0318` になる（2026-10-18 に、`v0.0.7` で、`Lib.Other` を取り込む `Lib/Text.bnt` を直接指定すると `E0318` になり、プロジェクトのディレクトリ（project directory）を指定すると誤りがないことを確かめた）。`--root` を付ければ、このファイルをプロジェクトの入口として正しい根で検査できる。書いたファイルの名前が `package.bnt` のときは、処理系（language implementation）が `--root` の入口に設定のファイルを受けずに使い方の誤りにするので、プロジェクトのディレクトリ（project directory）を渡して全体を検査する。`package.bnt` の誤りはどの入口にも響くので、全体の検査が意味に合う。

【方針】評価のために、利用者の設定の `restricted.after_write_check = false` で書いた後の検査（check after write）を止められる（既定は `true`）。止めたときは、`write`・`edit` の結果に検査の結果を添えず、集計の `after_write_checks` は 0 になる。システムプロンプトと道具（tool）の説明の文は変えない（今の文は書いた後の検査（check after write）に触れていない）。理由: この比較で、検査の有無のほかの条件を揃える（比較を終えた後も、評価のために残す）。

この段落は、`package.bnt` を書いてプロジェクトの全体を検査するときと、`benitoite_check` を `tests` を真にしてディレクトリに掛けるときに当たる。`test --check` にディレクトリを渡したときの入口は、ディレクトリの下の `.bnt` のファイルのうち、`package.bnt` と下位のパッケージ（プロジェクトの根より下で `package.bnt` を持つディレクトリ）の中のものを除く、すべてのファイルである。テストも `main` も持たないファイル、`.env.bnt`、`.git/` の下の `.bnt` のファイルも入口になる。処理系は、ディレクトリを辿るときにシンボリックリンクを辿らず、名前付きのパイプを飛ばす。読めない下のディレクトリがあると、位置（`primary`）が `null` の `E0101` を一件だけ書いて終わり、ほかのファイルの診断を書かない（いずれも 2026-10-18 に `v0.0.7` で確かめた）。

書いた後の検査（check after write）の時間は、次のとおり測った。2026-12-08 に、macOS 27.2.1 と Apple M4（10 コア）の機械で、`--root` を持つ処理系（印 `importRoot`）の `test --check --diagnostics=json` を、入口の数を変えた合成のプロジェクトに掛け、全体の検査と `--root` で一つのファイルを検査する場合の両方について、5 回の時間の中央値を測った。測ったのはサンドボックスの外である。

| 入口の数 | 10 | 100 | 300 | 500 | 1,000 |
|---|---|---|---|---|---|
| 全体の検査の時間の中央値（秒） | 0.019 | 0.105 | 0.287 | 0.484 | 0.955 |
| `--root` で一つのファイルの検査の時間の中央値（秒） | 0.009 | 0.009 | 0.009 | 0.009 | 0.010 |

時間は入口の数にほぼ比例し（全体の検査で入口一つにつき約 1 ms）、処理系は入口を複数のスレッドで検査し、同時に検査する入口の数に応じてメモリを使う（[Benitoite の設計書 06-04](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/design/06-tooling/06-04-test-runner.md#non-executing-test-inspection)の「Non-executing test inspection」）。この比で延ばすと、全体の検査は、書く道具（tool）の応答の時間の目安とする 1 秒を約 1,000 の入口で超え、検査の時間の上限（30 秒）を約 30,000 の入口で超える。`--root` で書いたファイルだけを検査する時間は、入口の数によらず約 0.01 秒である。時間の上限を超えたときは、後述のとおり検査が終わらなかったことを示すだけであり、書いたことは変わらない。

【決定】次のときは検査せず、書いた結果の行（`Wrote <path> (<N> lines).`）の次の行に、その理由を一行で添える。

- 書いたファイルがプロジェクトのディレクトリ（project directory）の外（セッションの一時ディレクトリ（session temp directory））にあるとき: `Not checked automatically: <path> is outside the project directory.` 理由: 処理系は、根の外のファイルを `--root` の入口に受けず、使い方の誤り（終了状態 2）にする（処理系の CLI の設計書の「Specifying directories (first release)」の `--root` の段落）。`benitoiteh` はその前に判定して検査しない。一時ディレクトリ（session temp directory）のスクリプトは、LLM が `benitoite_check` で検査できる。
- 書いたファイルが下位のパッケージの中にあるとき: `Not checked automatically: <path> is in a nested package.` 理由: 処理系は、根と入口の間に `package.bnt` を持つディレクトリがあるファイルを `--root` の入口に受けず、使い方の誤り（終了状態 2）にする（同じ段落）。`benitoiteh` はその前に判定して検査しない。

【決定】検査したときは、書いた結果の行の次の行に、次のどれかを置く。診断を文で示すのは、書いたファイルの診断と位置が `null` の診断だけとし、ほかのファイルの診断は件数だけを示す。診断の文の形、重なった診断のまとめ方、`benitoiteh` が読まないファイルの診断の扱いは、[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「終了状態と診断の受け渡し」による。

- 書いたファイルに診断がなく、位置が `null` の誤りもないとき: `Check of <path> after this change: ok`
- 書いたファイルに診断があるか、位置が `null` の誤りがあるとき: `Check of <path> after this change:` の行に続けて、その診断を示す。理由: 位置が `null` の誤りは、どのファイルのものか分からない。前述の発見の失敗のように、ほかのファイルを検査せずに終わったことを示すこともあるので、`ok` と示すと、検査していないファイルが通ったと LLM に誤らせる。
- 検査が終わらなかったとき（使い方の誤り、処理系の不具合、時間切れ、取り消し）: `Check of <path> after this change did not complete: <reason>.`

書いたファイルだけを検査したときは、結果の行（`Check of <path> after this change: ok` の行、または `Check of <path> after this change:` の行と続く診断）の次の行に、`Files that import <path> were not checked. Use benitoite_check with tests=true on the project directory to check them.` を添える。`<path>` は結果の行と同じ表示のパスとする。理由: 書いたファイルを取り込むファイルは検査していないので、LLM が全体の検査を求める道を示す。`package.bnt` を書いて全体を検査したときと、検査が終わらなかったときは添えない。

ほかのファイルに診断があれば、固定の文を添えたときはその後に、添えないときは結果の行（診断があるときはその続き）の後に、`<n> diagnostics in other files. Use benitoite_check with tests=true on the project directory to see them.` を添え、`benitoiteh` が読まないファイルに診断があれば、04-01 の件数の行を添える。件数の行は、件数が 1 のときに単数の形（`1 diagnostic in another file. Use benitoite_check with tests=true on the project directory to see it.`）を使う。理由: 件数の行は固定の文であり、一件のときに複数の形を使うと英文として誤る。`diagnostic(s)` の形より、単数と複数の対で書くほうが読みやすい。

診断がどのファイルのものかは、診断の位置のパスを `read` と同じ規則で解いた実のパスと、書いたファイルの実のパスを比べて決める。

【決定】検査の結果が誤りでも、検査が終わらなくても、書くことは成功しているので、道具（tool）の結果に誤りの印を付けない。理由: 誤りの印を付けると、LLM が同じ書き込みをやり直すことがある。ほかのファイルの診断を件数だけにするのは、書いた変更と関係のない誤りで道具（tool）の結果を長くしないためである。件数に現れるのは、書いたファイルを入口として検査した範囲の診断であり、書いたファイルを取り込むファイルは検査していない。そのことは、書いたファイルだけを検査したときに添える文で示す。

### bash（通常モード）

```json
{ "command": "string", "timeout": "integer (seconds, optional)",
  "escalate": "boolean (optional)", "justification": "string (optional)" }
```

- `bash -c <command>` を、プロジェクトのディレクトリ（project directory）を作業ディレクトリとして、新しいプロセスグループで起動する。`bash` がなければ `sh -c` を使う。呼び出しごとに新しいシェルを起動し、前の呼び出しのシェルの状態（作業ディレクトリ、変数）は引き継がない（2026-11-16 に設計者が承認した）。
- 標準入力は空にし、環境から LLM の提供者（provider）のキーの変数を除く（[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「処理系の起動」と同じ規則）。
- 時間の上限は既定 120 秒、`timeout` で 600 秒まで延ばせる。過ぎたら、プロセスグループに `SIGTERM` を送り、10 秒で終わらなければ `SIGKILL` を送る。コマンドが終わった後にプロセスグループに残ったプロセスには、すぐに `SIGKILL` を送る。理由: 背景に残したプロセスが、後の道具（tool）の判定と実行の間にファイルを差し替えることを防ぐ。新しいセッション（`setsid`）でグループを抜けたプロセスの扱いは、[OS のサンドボックス](../03-safety/03-02-sandbox.md)の「子プロセスの後始末」で定める。
- 標準出力と標準エラー出力をまとめて受け取り、末尾の 2,000 行か 50 KiB を返す。切り詰めたときは、出力をセッションのディレクトリの `spill/` に書き、`[Showing last lines A-B of N. Full output: <path>]` を付ける。`spill/` のファイルは `read` で読める（後述の「出力の切り詰め」）。
- 終了状態が 0 でなければ、末尾に `[exit code: N]` を付け、誤りの印を付ける。0 のときも `[exit code: 0]` を付ける。理由: DeepSeek Harness の評価の構成は、すべてのコマンドの結果に終了状態を付けており、モデルはこの印を見て失敗を調べる（[先行事例](../08-appendix/08-01-prior-art.md)）。
- コマンドは OS のサンドボックス（OS sandbox）の中で動く（[OS のサンドボックス](../03-safety/03-02-sandbox.md)の「通常モードの方針」）。サンドボックスに拒否（denial）されたと見られるとき（`Operation not permitted` などの文と、0 でない終了状態）は、`[sandbox: the command may have been blocked by the sandbox. If it must run outside the sandbox, call bash again with escalate=true and a justification; the user will be asked.]` を付ける。macOS では、続けて、Seatbelt が記録した拒否の一件ごとに `[sandbox denied: <操作> <対象> (<プログラム>)]` を付ける（[OS のサンドボックス](../03-safety/03-02-sandbox.md)の「拒否の検出」）。
- `escalate` が真のときは、サンドボックスの外で動かす要求として、利用者の承認を受けてから実行する（[利用者の確認](../03-safety/03-03-approval.md)の「通常モードの承認の方針」）。`justification` は承認の画面に示す。

### benitoite_check

```json
{ "path": "string", "tests": "boolean (optional)" }
```

- `benitoite check --diagnostics=json <path>` を実行し、誤りも警告もなければ `ok`、あれば診断を返す。ディレクトリを指定したときは、その中の `main.bnt` を検査する（処理系の規則）。
- 【決定】ファイルを渡したときは単一ファイルの入口になり、隣の `package.bnt` の設定と依存は効かない。設定と依存を使うにはプロジェクトのディレクトリ（project directory）を渡す。理由: 処理系（`v0.0.15`）は、ファイルを渡すとそのファイルを単一ファイルの入口として扱い、隣の `package.bnt` を読まない（[CLI](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/design/06-tooling/06-01-cli.md)の「Specifying directories (first release)」）。処理系の規則と `benitoiteh` の説明を揃え、依存を使うプロジェクトの検査（check）が黙って設定を落とさないようにする。
- `tests` が真のときは、`benitoite test --check --diagnostics=json <path>` を実行する。`main` を要さず、テストを実行せずに、`test` と同じ選び方の対象（ファイルか、ディレクトリの下の入口。入口は前述の「書いた後の検査（制限モード）」のとおり）を検査する。理由: 同梱の Skill は、テストのファイルを `benitoite test --check` で検査するよう求めている（[文脈の管理](01-04-context.md)の「Benitoite の Skill の置き方」）。直接指定したファイルは、その親のディレクトリを根として取り込みを解く（処理系の規則）ので、道具（tool）の説明の文に、下のディレクトリのモジュールを検査するときはプロジェクトのディレクトリ（project directory）を `tests` を真にして指定するよう書く。
- 【決定】`path` は、そのモードの `read` と同じ規則で解く。ファイルは、`read` と同じ開き方で開いた記述子の実のパスを処理系に渡す。ディレクトリは、`glob` と `grep` の `path` と同じ判定（制限モード（restricted mode）ではプロジェクトの下に限り、読まないファイルの規則を当てる）を通した実のパスを渡す。理由: 処理系に渡すものと範囲の判定に使ったものを揃える（[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「処理系の起動」）。`read` が開かないディレクトリを検査させると、その下のファイルの診断を LLM に示しうる。
- 【決定】結果は、終了状態と診断から次のとおり作る（終了状態の読み方は[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「終了状態と診断の受け渡し」による）。診断の文の形、重なった診断のまとめ方、`benitoiteh` が読まないファイルの診断の扱い、20 件の上限も同じ節による。
  - 診断がないとき: `ok`。
  - 警告だけのとき: 診断を、誤りの印を付けずに返す。
  - 検査の誤りのとき: 診断を、誤りの印を付けて返す。
  - 使い方の誤り、処理系の不具合、時間切れのとき: `Could not check <path> with the Benitoite processor: <reason>.` を、誤りの印を付けて返す。診断が 16 MiB を超えたときだけは、04-01 の「処理系の起動」の文を返す。
  - 処理系を使えないとき（本番では道具（tool）が一覧にないので生じない）: `<reason>` を `the processor is not available in this session` とした同じ形の文を返す。
- 制限モード（restricted mode）の検査と修正の回数（check-fix count）の数え方は、[エージェントのループ](01-01-agent-loop.md)の「上限」で定める。

### benitoite_run（制限モード）

```json
{ "path": "string", "args": ["string (optional)"], "stdin": "string (optional)", "timeout": "integer (seconds, optional, max 600)", "write_agents": "boolean (optional)" }
```

- `path` は `.bnt` のファイルかプロジェクトのディレクトリ（project directory）とする。ディレクトリは `main.bnt` を入口にし、直下の `package.bnt` の設定と依存を使う。ファイルは単一ファイルの入口であり、隣の `package.bnt` を読まず、依存を宣言できない。名前が `package.bnt` のファイルは、リンクを解いた後の実のパスの名前で判定し、処理系を起動せずに `package.bnt is a settings file and cannot be run. Pass the project directory or another .bnt file.` を返す。理由: 設定のファイルは入口にできない（[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「処理系の起動」）。入口の形がファイルかディレクトリかは、リンクを解いた後の実のパスで決める。確認の後、実行の直前に種類が変わっていれば、`The path is no longer the entry form that was inspected. Call the tool again to inspect it.` を道具（tool）の誤りとして返す。
- 表示のパスが空になるとき（入口がプロジェクトの根そのもの）は `.` と示す。
- 【決定】`write_agents` を真にすると、この一回だけ、スクリプトが `.agents` の下に書けるようにする（[OS のサンドボックス](../03-safety/03-02-sandbox.md)の「.agents の守り」）。報告のエフェクトに `File.Write` がなければ、確認を求めずに `write_agents requires a script whose effects include File.Write. Remove write_agents, or write the files from main.` を返す。真のときは、前に同じエフェクトを確認していても、実行の前の確認（pre-run confirmation）を毎回受ける（[利用者の確認](../03-safety/03-03-approval.md)の「.agents への書き込み」）。`benitoite_test` と `benitoite_scratch` も同じ引数を持ち、同じに扱う。`benitoite_scratch` は、`write_agents` が真なら確認なしの範囲（auto-run effects）に収まっても確認を受ける。

1. `benitoite check --report=json <path>` で、実行の前の検査の報告（inspection report）を得る（[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「実行の前の検査の報告」）。検査の誤りがあれば、実行せずに診断を返す。報告を確定した結果として使えなければ、実行せずに理由を返す。報告の `entryForm` が、ハーネス（harness）が渡した入口の形と違えば、報告を無効にする。欄が無いときと `null` は渡した形を使い、知らない綴りと文字列でない値は報告を無効にする。
2. 報告のエフェクトについて、実行の前の確認（pre-run confirmation）を行う（[利用者の確認](../03-safety/03-03-approval.md)の「制限モードの確認」）。拒否されたら、`The user declined to run <path> with effects: <list>. Ask the user how to proceed, or change the script.` を返す。確認を受けたときは、実行の直前に報告を得直し、その集合が確認した範囲に収まるときだけ次に進む（[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「実行の前の検査の報告」）。
3. 報告のエフェクトから作った方針の OS のサンドボックス（OS sandbox）の中で、同じ集合を `--allow-effects` に、`--work=<プロジェクト>`・`--tmp=<実行ごとのディレクトリ>` を加えて `benitoite run` を実行し、終了状態、標準出力、標準エラー出力（診断を除く）、診断を返す。処理系が `E0512` で実行を断ったときは、報告の後にスクリプトが変えられたことを添える（[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「終了状態と診断の受け渡し」）。`--secrets` は渡さない。`{secrets}` を要するスクリプトは R0302 で止まる。
- 【決定】報告のエフェクトに `Http.Connect` を含み `Http.Listen` を含まないときは、実行ごとに `benitoiteh` の中継を立て、`--http-proxy=<中継の URL>` を `--allow-effects` の後、基点と入口の前に加える。`Http.Listen` を含むときは中継を立てず、OS のサンドボックス（OS sandbox）で IP の通信をすべて許す。どちらも含まないときは中継も IP の通信も許さない。子の環境には `HTTP_PROXY`・`HTTPS_PROXY`・`ALL_PROXY` と小文字の三つに同じ URL を入れ、`NO_PROXY`・`no_proxy` を除く。これにより、`Process.Run` で起動したプログラムも同じ中継を使う。macOS では、中継の URL に呼び出しごとの合言葉を含める。合言葉は `--http-proxy` と子の環境の変数に入り、許したプログラムにも渡るが、実行の途中の確認と道具（tool）の結果には示さない。Linux では、中継の待ち受けがネットワークの名前空間の中だけにあり外のプロセスから届かないので、合言葉を付けない。macOS では、中継を立てられなければ、実行せずに道具（tool）の誤りにする。Linux では、親が補助から中継の待ち受けを受け取れないか、中継を起こせないときは、補助に止める合図を送り、子を回収してから道具（tool）の誤りにする。補助は待ち受けを親へ送った後に目的のプログラムを起動するので、目的のプログラムが動き始めてから止まることがある。理由: `Http.Connect` の宛先をハーネス（harness）の門で選び、OS のサンドボックス（OS sandbox）には中継の口だけを許す（[OS のサンドボックス](../03-safety/03-02-sandbox.md)の「通信の中継」）。
- 【決定】中継には、報告の `Http.Connect` の原子のうち、全対象でなく、利用者が確認の画面（confirmation screen）で見た範囲の原子に覆われるものだけを名指しとして渡す。名指しの原子が覆う宛先は尋ねずに通し、名前が私的なアドレスに解けても断らない。名指しでない IP アドレスと、私的なアドレスに解ける名前は断り、ほかの名前は `[restricted] allowed_domains`、このセッションで許した名前、この実行の途中の確認で通す。実行の途中の確認の鍵の行は `[y] allow for this run  [s] allow this domain for this session  [n] decline` とし、ACP の一度だけ許す選択肢の名前は `Allow for this run` とする。評価の例外の口は、利用者の設定の `[restricted] relay_loopback_port` か `exec` の `--relay-loopback-port` でだけ指定でき、`127.0.0.1:<番号>` にだけ効く。中継の規則の詳細は[OS のサンドボックス](../03-safety/03-02-sandbox.md)の「通信の中継」による。
- 中継が断った宛先と理由は、`bash` と同じ形の行として結果に添える。置く位置は、終了状態と時間切れ・取り消し・残ったプロセスの行の後、基点を渡さなかった行と `Limits:` の行の前とする。
- `stdin` は子プロセスの標準入力に書いてから閉じる。省いたときは空とする。
- `--work` には `benitoiteh` のプロジェクトの実のパスを、`--tmp` には実行ごとに新しく作ったセッションの一時ディレクトリ（session temp directory）の下のディレクトリを渡す。`--tmp` は実行の直前に作り、実行の前の検査の問い合わせには作らない。作れなければ道具（tool）の誤りとし、セッションの一時ディレクトリ（session temp directory）そのものや決まった名前へ切り替えない。実行ごとには消さず、セッションの終わりの削除に任せる（[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「処理系の起動」）。
- `--work`・`--tmp` の値が処理系の登録の規則に合わないときは、その基点を渡さない。渡さなかった基点と理由を結果に一行で示す。その基点を要するスクリプトは R0302 で止まる。プロジェクトの実のパスが UTF-8 でないときは、処理系が作業ディレクトリを読めず、どの実行も止まる（[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「処理系の起動」）。
- 出力は、標準出力と標準エラー出力のそれぞれについて末尾の 1,000 行か 25 KiB を返し、`bash` と同じく `spill/` に書く。
- 【決定】報告の実行の上限のうち、出どころ（`source`）が `default` でない欄があれば、実行の結果の本文に `Limits: wasm-memory 4GiB (package.bnt; default 64MiB)` の形の一行を足す。承認の経路（対話の確認、記憶で通した呼び出し、非対話（non-interactive）の `--allow`）にもモードにも結び付けず、実行のたびに示す。出す欄が無ければ足さない。理由: 非対話（non-interactive）では確認の画面（confirmation screen）が無く、二度目以後は記憶で承認の枝を通らないため、結果に残さないと既定と違う上限がセッションの記録から抜ける。
- 時間の上限は既定 120 秒、`timeout` で 600 秒まで延ばせる。止め方は[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「処理系の起動」による。

`Log` は確認と報告の集合に含めるが、OS の書き込み・通信・プログラムの起動の範囲を広げない。ファイルなどへ出す受け手のエフェクトは別に確認する（[OS のサンドボックス](../03-safety/03-02-sandbox.md)の「制限モードの方針」）。

### benitoite_test（制限モード）

```json
{ "paths": ["string"], "write_agents": "boolean (optional)" }
```

- `paths` は `.bnt` のファイルかディレクトリのパスとする。同じパスを重ねて指定したときは一つにまとめる。ディレクトリを受け付ける理由は[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「実行の前の検査の報告」に書いた。
- 実行では `benitoite_run` と同じく `--work=<プロジェクト>`・`--tmp=<実行ごとのディレクトリ>` を渡す。登録の規則に合わない基点は渡さず、渡さなかった基点と理由を結果に一行で示す。報告の `entryForm` は照合しない。理由: テストの報告は Target ごとに入口の形を持ち、ファイルとディレクトリを混ぜた対象を一つの報告として返すため、一つの形に照合すると正しい報告まで無効にしうる（同「実行の前の検査の報告」）。
- 【決定】ファイルを渡したときは単一ファイルの入口になり、隣の `package.bnt` の設定と依存は効かない。設定と依存を使うにはプロジェクトのディレクトリ（project directory）を渡す。理由: `benitoite_check` と同じ処理系の規則による（同「benitoite_check」）。
- 【決定】`paths` は 1 個以上 100 個までとする。空の配列は `paths must contain at least one .bnt file or directory.`、100 個を超えた配列は `paths must contain at most 100 entries.` を道具（tool）の誤りとして返す。各要素は `benitoite_check` の `path` と同じ規則で解き、ファイルの実のパスの拡張子が `.bnt` でないときと、実のパスが UTF-8 でないときは、`Each path must be a UTF-8 path to a .bnt file or a directory. Choose readable Benitoite tests.` を返す。理由: 要素ごとにファイルを開いて範囲を判定し、処理系の引数にも並べるので、数に上限を置いて一回の呼び出しの手間を限る。100 個は、一つの依頼（request）で選ぶテストの対象として十分に大きい。
- 【決定】重ねて指定したものをまとめるのは、実のパスが同じものだけとする。ディレクトリとその下のファイルを両方指定したときは、処理系と同じく、そのファイルのテストを二度実行する。理由: 処理系は明示したパスの並びと重なりを保つ（Inspecting before execution）。ディレクトリの下のどのファイルが入口になるか（`package.bnt` と入れ子のパッケージを除く規則）を `benitoiteh` が真似て判定すると、処理系と食い違いうる。
- `benitoite test --check --report=json <paths>` で報告を得て、選んだテストの関数のエフェクトの和について確認を受けてから、同じ集合を `--allow-effects` に渡して `benitoite test --diagnostics=json <paths>` を実行する。サンドボックスの方針（sandbox policy）は、`main` のエフェクトの代わりにこの和から、`benitoite_run` と同じ規則で決める（[OS のサンドボックス](../03-safety/03-02-sandbox.md)の「制限モードの方針」）。和が `Http.Connect` を含み `Http.Listen` を含まないときは、`benitoite_run` と同じく実行ごとの中継を立て、`--http-proxy` と子の環境のプロキシの変数を渡す。断った宛先と理由も `benitoite_run` と同じく結果に添える。どれかの対象に検査の誤りがあれば、報告は完全でないので、どのテストも実行せずに診断を返す。
- 確認を拒否されたら、`The user declined to run tests in <paths> with effects: <list>. Ask the user how to proceed, or change the tests.` を返す。確認を受けた後に報告を得直すことは `benitoite_run` と同じである。
- 結果は、失敗したテストの名前、位置、理由（表明が外れたときは比べた二つの値 `left`・`right`）、成功と失敗の数、実行しなかった対象の数とする。結果の作り方、`benitoiteh` が読まないファイルのテストを件数だけにする規則、テストが通ったと示す条件は、[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「終了状態と診断の受け渡し」で定める。
- 【決定】報告の実行の上限のうち、出どころが `default` でない欄があれば、結果の本文に `Limits:` の一行を足す。同じ（欄、値、出どころ）の組は一度だけ示し、その組を持つ対象の件数と、道具（tool）が解決した対象のパスを `; targets: <パス,...>` の形で添える。承認の経路とモードによらず示す。理由: 同じ `package.bnt` の下の多くの入口で同じ行が繰り返されると、結果が長くなり、かつ二度目以後の実行で記録から抜けるためである。
- 【決定】失敗したテストは、出た順に先頭 20 件を示し、残りの件数を `[<n> more failed tests not shown. Fix the ones above, then run the tests again.]` で示す。1 件のときは `[1 more failed test not shown. Fix the ones above, then run the tests again.]` と単数にする。数えるのは、読まないファイルのテストを件数だけにした後に残った行である。理由: テストごとの出力の上限（後述の「出力の切り詰め」）だけでは、失敗が多いと結果が 64 KiB を超え、中ほどの切り詰めで失敗の行が途中で欠ける。診断の 20 件の上限と揃えれば、LLM は上から直して実行し直す同じ手順で進められる。

`Log` も選んだテストの宣言の上限の和に含め、独立した名前として確認する。文書の例は `benitoite_check` の `tests` が真のときも `benitoite_test` も対象に含めず、`--doc` を付けない。理由: 文書の例を扱う形式 2 は実装せず、形式 1 の通常のテストについて、検査と実行の対象を揃える。

### benitoite_scratch（制限モード）

```json
{ "code": "string", "args": ["string (optional)"], "stdin": "string (optional)", "write_agents": "boolean (optional)" }
```

- `code` は 64 MiB までとし、先頭の 8 KiB に NUL を含むものは拒む。新しい名前は 128 回まで試す。`code` を、セッションごとの一時ディレクトリ（session temp directory）に新しい名前の `.bnt` のファイル（`scratch-<n>.bnt`）として書き、`benitoite_run` と同じく実行の前の検査の報告（inspection report）を得て、エフェクト（effect）が確認なしの範囲（auto-run effects）に収まれば確認なしで実行する。実行では、報告のエフェクトを `--allow-effects` に渡す。範囲を超えれば、`benitoite_run` と同じく確認を受ける。確認なしの範囲（auto-run effects）と、確認なしで実行するときの読める範囲は、[利用者の確認](../03-safety/03-03-approval.md)の「一時的なスクリプト」で定める。出力の扱いと時間の上限は `benitoite_run` と同じとする。
- 実行では `benitoite_run` と同じく `--work=<プロジェクト>`・`--tmp=<実行ごとのディレクトリ>` を渡す。報告のエフェクトに `Http.Connect` を含み `Http.Listen` を含まないときは、同じく実行ごとの中継を立て、`--http-proxy` と子の環境のプロキシの変数を渡す。入口の形は単一ファイルである。報告の `entryForm` を単一ファイルの入口として照合する（欄が無いときは渡した形を使う。照合の規則は[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「実行の前の検査の報告」）。
- 結果に、書いた一時ファイルのパスを含める。役に立ったスクリプトは、LLM が `read` で読んで `write` でプロジェクトへ写せる。
- `Log` は確認なしの既定に含める。利用者の `restricted.scratch_auto_effects` にも引き続き書け、既定と設定の集合の和として扱う。受け手に残った `File.Write` などは別に許可を要する。`benitoite_run` と `benitoite_test` はこの確認なしの範囲（auto-run effects）を引き継がず、対話ではその対象について確認した範囲、非対話（non-interactive）では `--allow` の範囲だけを許す。
- 一時的なスクリプト（scratch script）の根のディレクトリは一時ディレクトリ（session temp directory）なので、プロジェクトのモジュールは取り込めない。依存（`dependency`）も使えない（処理系は単一ファイルの入口で `dependency` を E0932 で断る）。

### benitoite_package_update（制限モード）

```json
{ "alias": "string (optional)" }
```

- `benitoite package update --diagnostics=json [<alias>] <プロジェクトの根>` を起動する。`add`・`move` は起動しない。根はハーネス（harness）のプロジェクトの根だけとし、`alias` は省略できる。`alias` は大文字で始まる ASCII の識別子で、`Benitoite` でないものに限る（処理系の `valid_alias` と同じ）。
- 【決定】版上げの順は、根と依存の `package.bnt` の `language` を `edit` で上げ、この道具（tool）を呼び、`benitoite_check` で確かめる、とする。`package update` は `language` を変えない。
- 【決定】書き込みは二段にする。一度目の呼び出しは下見（preview）であり、処理系を OS のサンドボックス（OS sandbox）の中で起動して出力と書き換えた後の `package.bnt`（B1）を得る。macOS では処理系が本物の `package.bnt` を一時的に書き換えるので、ハーネス（harness）は確認の前に元の内容（B0）へ戻す。Linux では、セッションの `sandbox/` の下に作った段の場所 S に B0 の写しを置き、根を S に重ねて処理系を動かす。本物の `package.bnt` は変えず、S の `package.bnt` を B1 として読んでから S を消す。二度目の呼び出しは、利用者が確認した後に、今の内容がまだ B0 のときだけ B1 を書く。確認の後に B0 が変わっていれば書かずに誤りを返す。巻き戻し（rewind）のために、下見の前と書き込みの前に時点（point）を作るのは、本物を書き換える macOS の形だけとする。S の形は本物を変えないので、下見の前の時点を作らず、読んだ版も消さない。
- 下見の後は、処理系の終わり方によらず B1 を読む。macOS では、B1 を読んで B0 に戻し、読んだ版を消す。ハーネス（harness）が起動した子の番号の一時ファイル `<根>/.package.bnt.package-<pid>` だけを消し、子の番号を確かめた枝では、ほかの番号の一時ファイルは名前を結果に報告するだけで失敗にしない。子の番号を確かめられない枝では、消さずに名前を示して失敗にする。下見の後に `package.bnt` が無ければ、B0 を新しく作る形で書き戻してから一時ファイルを片付け、`PACKAGE_MISSING_AFTER` の道具（tool）の誤りにする。Linux では、S の `package.bnt` を、S のディレクトリの記述子からリンクを辿らずに開き、通常のファイルで固いリンクが一つ、自分の所有であることを確かめて読む。本物の `package.bnt` が B0 のままであることを確かめ、違えば書かずに誤りにする。本物を戻す処理も、本物の根の一時ファイルを探す処理もしない。S は成功、失敗、時間切れ、取り消し、起動の失敗のどの終わり方でも、リンクを辿らずに消す。消せなければ、そのことを結果の文に書く（誤りにはしない）。子が残りうるときは、S をまだ書き換えうるので、B1 を確認の候補にせず、会話を止める。
- 【決定】書くときは毎回、依存の別名、パッケージの名前、ハッシュの前後、エフェクトの `+`/`-` の差、部品の行を示して確認を受ける。確認は記憶しない。前のエフェクトの記録がないときは、すべてを `+` と偽らず「前の記録なし。今の集合: …」と示す。依存の `path` は画面に示さない。理由: 処理系の出力に `path` が無く、示すには `package.bnt` の構文をハーネスに写すことになる。根の外の `path` の依存を読むことは `benitoite_check` と同じである。
- `updated` の塊が無い（`unchanged`・`no dependencies with hash to update`）ときは確認せず、処理系の出力を返す。
- 【決定】処理系の出力は v0.0.15 の文の形を厳密に読み、知らない行、同じ別名の二度目、別名の食い違い、`\t` 以外の制御文字、`in <file>` が根の `package.bnt` と一致しないときは、書かずに「処理系の出力を読めなかった」と返す。読んだ結果と B0・B1 を照らし、`updated` があるときだけ B1 が B0 と違い、無いときは等しいことを確かめる。Linux では、本物の `package.bnt` が下見の間に B0 から変わっていれば、S の結果を使わずに誤りにする。bubblewrap の起動の失敗（終了状態 1 と、処理系の診断の JSON でない標準エラー）は、処理系の診断として読まず、下見の見え方を作れなかった誤りにする。
- E0126 の `message` が ``cannot write `<根>/main.bnt` `` と完全に等しいとき、または E0911 の `message` が `` `language` is written both at the start of `<根>/main.bnt` and in `package.bnt` `` か `` `dependency` is written both at the start of `<根>/main.bnt` and in `package.bnt` `` と完全に等しいときは、依存が `main.bnt` にあるので書かずに断り、`language` と `dependency` を `edit` で `package.bnt` に移してからやり直すよう返す。`package.bnt` が無いときも同じ文を返す。そのほかの診断は `benitoite_check` と同じ形で返し、終了状態が 0 でないときは書かない。
- 非対話（non-interactive。`exec` と ACP の `--approval never`）では、`package.bnt` の種類や存在も調べず、処理系も起動せずに断る。理由: 下見は記録を書き換える候補を作り、macOS では本物の `package.bnt` を一時的に書き換えるので、確認できない実行では起動しないこと自体に意味がある。Linux でも、確認なしに処理系を動かして候補を作らない。
- `edit` で `hash`・`effects` を直接書けることは防がない。それらは監査の記録であり、この確認は差を利用者に見せるためのものである（[セキュリティモデル](../03-safety/03-01-security-model.md)の「保証しないこと」）。
- Linux では、この道具（tool）の下見だけ、段の場所 S を根に重ね、Landlock の書き込みの権利を S に与える。読み取りだけで重ねた項目の下では通常のファイルの書き込みをマウントが止め、既存の FIFO は書き込みで開ける（[OS のサンドボックス](../03-safety/03-02-sandbox.md)の「Linux のファイルシステムの見え方」）。

### benitoite_explain と benitoite_reference

```json
{ "code": "string" }
{ "name": "string (optional)", "offset": "integer (optional)", "limit": "integer (optional)" }
```

- 中身は [Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「参照の文書と診断の説明」で定める。
- 【決定】`benitoite_reference` の道具（tool）の定義（説明の文と引数）は、処理系から得た一覧に依らない固定の文とする。説明の文には、`v0.0.15` の主な名前（`idioms`・`grammar`・`common-mistakes`・`language-comparison`・`diagnostics`・`inspection`）を例として挙げ、`stdlib/index` でモジュールの一覧を得られることと、`name` を省くと引ける名前の一覧を返すことを書く。`name` を省いたときと、一覧にない名前を指定したときは、処理系の `skill list` から作った引ける名前の一覧を返す（一覧にない名前は誤りの印を付ける）。理由: 道具（tool）の定義をモードだけで決まる形に保てば、プロンプトのキャッシュ（prompt cache）が処理系の版に依らず効き、道具（tool）の定義の全文をテストで固定できる（[文脈の管理](01-04-context.md)の「文脈の構成」、[テスト](../07-quality/07-01-testing.md)の「LLM に見せる文の固定」）。
- 通常モード（normal mode）では、`name` に `SKILL` を指定すると同梱の Skill の `SKILL.md` を返す（[文脈の管理](01-04-context.md)の「Benitoite の Skill の置き方」）。
- `read` と同じく、2,000 行か 50 KiB で区切り、続きの読み方を示す。

### create_project（制限モード）

```json
{ "path": "string" }
```

- 利用者の確認を受けてから、まだないディレクトリを作り、雛形（template）の `main.bnt` を置く。確認の画面（confirmation screen）には絶対パスを示す。すでにあるパスには作らない（ADR 0344 の決定 2）。作る場所が書ける場所の検査（writable-root check。[OS のサンドボックス](../03-safety/03-02-sandbox.md)の「書ける場所の検査」）に当たれば、作らずに誤りを返す。
- 親のディレクトリはすでにあることを要し、作らない。最後の要素は、リンクを辿らずに新しく作る（すでにあれば誤り）。
- 作ったディレクトリは、以後のセッションのプロジェクトのディレクトリ（project directory）になる。前のプロジェクトのディレクトリ（project directory）は、道具（tool）の読み書きの範囲とサンドボックスの書ける場所（writable roots）から外す。理由: 読み書きの範囲を一つのディレクトリに保つと、範囲の判定と OS のサンドボックス（OS sandbox）の指定が単純になる。
- プロジェクトのディレクトリ（project directory）を変えたことは、セッションの記録にイベントとして書き、環境の情報の変化として LLM に伝える（[文脈の管理](01-04-context.md)の「環境の情報」）。巻き戻し（rewind）の記録は、新しいディレクトリについて新しく始める。確認したエフェクトの記録と、読んだファイルの版の記録は消す。`--continue` は、記録の最後のプロジェクトのディレクトリ（project directory）で照合する。理由: 前のプロジェクトで確認した範囲と読んだ版を、別のプロジェクトの同じ名前のファイルに当てはめないためである。
- 新しいディレクトリのプロジェクトの設定ファイルは読まない（設定ファイルは起動のときにだけ読む）。【決定】切り替えの後の `/new` と再開は、新しいディレクトリをプロジェクトとして始め、起動のときと同じく、その設定ファイルを読む。前のプロジェクトの `read.exclude` の規則は、新しいプロジェクトにも引き継ぐ（読まない範囲を狭めないため）。
- 【決定】雛形を書いた後の検査（check after write。[道具](01-03-tools.md)の「書いた後の検査（制限モード）」）は行わない。理由: 雛形は決まった文で、`v0.0.7` で検査を通ることを確かめてある。
- 【決定】雛形の `main.bnt` は、「hello, world.」を表示する次のプログラムとする（2026-10-18 に設計者が決めた）。`v0.0.7` の `fmt` の形に揃え、`check` と `run --allow-effects=Console.Write` が通ることを確かめた。

  ```benitoite
  import Benitoite.Unofficial.IO.Console

  function main() -> Unit uses Console.Write
    Console.writeLine("hello, world.")
  end function
  ```

  `language` の宣言は書かない。理由: 処理系は、今の版より古い宣言を、互換性の変更を経たものとして `E0908` にする（`v0.0.7` は `language "0.0.6"` を拒む）。決まった版を埋め込むと、処理系を新しくしたときに雛形が検査を通らない。宣言のない単独のスクリプトは、`v0.0.7` で検査と実行を通る。非対話（non-interactive）では、起動のときの `--project-parent` で指定したディレクトリの下にだけ作れる（ADR 0345 の決定 4 の `--dir` に当たる）。

### web_fetch

```json
{ "url": "string" }
```

- 事前検討（pre-study）の決定（ADR 0347）を引き継ぐ。`https` の GET だけを行い、クッキーと認証の情報を送らない。利用者の設定の一覧にあるドメインは確認なしで取得し、それ以外のドメインは、セッションで初めて取得するときに確認を受ける。一覧はプロジェクトの設定では広げられない。非対話（non-interactive）では一覧のドメインだけを取得する。
- リダイレクトは 5 回まで辿り、辿るたびに先のドメインを同じ規則で判定する。リダイレクトの先が `https` でなければ取得しない。確認が要るドメイン（一覧にも、このセッションで許したドメインにもないもの）へのリダイレクトは辿らずに止め、先の URL を結果に示す。LLM がその URL で改めて呼べば、確認を受ける。理由: 一つの道具（tool）の実行の途中に確認を挟むと、確認の流れ（確認を受けてから実行し直す形）で扱えない。
- 名前を解いて得たアドレスのどれかが、ループバック（`127.0.0.0/8`・`::1`）、プライベート（`10.0.0.0/8`・`172.16.0.0/12`・`192.168.0.0/16`・`fc00::/7`）、リンクローカル（`169.254.0.0/16`・`fe80::/10`）、CGNAT（`100.64.0.0/10`）、未指定（`0.0.0.0`・`::`）、および IPv4 を写した IPv6 でこれらに当たるもの、または機械自身の口に付いたアドレス（そのアドレスで bind できるもの）に入れば、一覧にあっても取得しない。判定したアドレスにそのまま接続し、名前を解き直さない。理由: LLM が組み立てた URL で、手元の計算機、クラウドの仮想機械の情報のサービス（`169.254.169.254`）、内側のネットワークのサービスを読ませないためである。判定と接続の間に名前の答えを変える攻撃（DNS rebinding）も、解き直さないことで防ぐ。
- 環境変数のプロキシの指定（`HTTPS_PROXY` など）を使わない。
- URL は一度だけ解析し、その結果から、確認に示すドメイン、名前の解決、TLS の証明書の照合に使うホストの名前、`Host` のヘッダ、接続するアドレスを作る。利用者の情報（`user@`）を含む URL は取得しない。HTTP のクライアントには、名前の解決を `benitoiteh` の判定済みのアドレスを返す処理に差し替えて渡し、自動のリダイレクトとプロキシを切る（`ureq` 3.4.2 の名前の解決の差し替えで、判定済みのアドレスにだけ接続し、`Host` のヘッダと TLS の名前が元のホストのままであることを、2026-10-17 に確かめた。判定済みのアドレスを使う要求は、ほかの要求の使い回しの接続で判定を迂回しないよう、専用の `Agent` を使う）。証明書は元のホストの名前で照合する。理由: 承認、判定、接続で URL を別々に解析すると、ホストの名前の解釈の違いで、判定していない先へ接続しうる。
- 圧縮した転送を求めない（`Accept-Encoding` を送らない）。受け取る本文の大きさの上限は 2 MiB とし、取得の全体の時間の上限は 30 秒とする。受け取る形式は HTML（`application/xhtml+xml` を含む）と文字（`text/*`）と JSON（`application/json` と `+json` を含む）に限り、HTML は本文の文字に変えて返す。返す量は `read` と同じく 50 KiB で区切る。応答の `Content-Encoding` が `identity` でなければ、取得しない。理由: 圧縮を受けると、受け取った量と展開した後の量が違い、上限の意味が曖昧になる。
- 確認なしで取得するドメインの一覧の既定は空とする。
- 【決定】一覧のドメインとの照合は、URL のホストの名前（ASCII の小文字に揃え、末尾の `.` を除いたもの）と一覧の項目の完全な一致とする。下位のドメインは含まない（`docs.rs` は `www.docs.rs` を許さない）。ホストの名前が ASCII でない URL と、ホストが IP のアドレスの URL は取得しない。ポートは既定（443）だけとする。理由: 照合の規則を単純にし、一覧の一つの項目で許す範囲を利用者が読み違えないようにする。IP のアドレスとほかのポートを許すと、一覧の外の公開のサービスを狙う URL を組み立てやすくなる。
- 【決定】取得しないアドレスには、前述のものに加えて、次のものを含める。IPv4 では、マルチキャスト（`224.0.0.0/4`）、予約（`240.0.0.0/4`、`255.255.255.255`）、`0.0.0.0/8`、`192.0.0.0/24`、文書用（`192.0.2.0/24`・`198.51.100.0/24`・`203.0.113.0/24`）、試験用（`198.18.0.0/15`）。IPv6 では、全体に割り当てられた範囲（`2000::/3`）の外のすべてと、その中の 6to4（`2002::/16`）、Teredo（`2001::/32`）、文書用（`2001:db8::/32`）。ただし NAT64 のよく知られた接頭辞 `64:ff9b::/96` は、埋め込まれた IPv4 のアドレスを取り出して IPv4 の規則で判定する。網の中で使う NAT64 の接頭辞 `64:ff9b:1::/48` は取得しない（RFC 8215 はこの中で /48 から /96 までの長さの接頭辞を許し、IPv4 の位置を一つに決められないため。私的な IPv4 を公開のアドレスに見せられる）。IPv4 を写した IPv6 と IPv4 と互換の IPv6（上位 96 ビットが 0）も、IPv4 の規則で判定する。理由: DNS64 の網では公開のサイトも NAT64 の形になるので一律には拒めないが、ゲートウェイを越えて私的な IPv4 に届く経路は防ぐ。IPv6 は許す範囲を挙げる形の方が漏れにくい。
- 【決定】ホストの名前は、ASCII の小文字に揃えて末尾の `.` を除いた後、各ラベルが英小文字と数字と `-` の 1〜63 文字、全体が 253 文字以内で、空のラベルを持たず、ラベルが二つ以上あるものだけを受け付ける（一つだけのラベル（`intranet` など）は、名前の解決が resolv.conf の search の一覧を当て、確認で示した名前と違う名前を解くため）。名前の解決には末尾に `.` を付けた名前を渡す（`ndots` の設定で search の一覧が当たらないように）。最後のラベルが数字だけのものと `0x` で始まるものは、IP のアドレスの別の書き方（`2130706433`、`0x7f.1`、`127.1` など。名前の解決が IP のアドレスとして解く）なので取得しない。名前の解決は、利用者の確認を受けた後（一覧のドメインは確認なしで）に行う。理由: 確認の前に一覧にないドメインを解くと、DNS の問い合わせに内容を載せて持ち出せる。
- 【決定】`web_fetch` は、確認を要しうるので、並べて実行しない（[利用者の確認](../03-safety/03-03-approval.md)の確認の流れは、一つずつ実行する道具（tool）だけが扱う）。

### update_plan

【方針】評価のために、利用者の設定の `agent.plan_tool = true` で、計画を書く道具（tool） `update_plan` を、両モードの道具（tool）の一覧の最後に加えられる（既定は `false`）。プロジェクトの設定ファイルでは受け付けない。理由: 計画の道具（tool）が長い課題（task）の成功率を上げるかは確かめていない（docs/todo の TODO-400）。効果は既定の形と比べてから採るかを決める（docs/todo の TODO-489）。信頼しないプロジェクトから、LLM に見せる道具（tool）を変えさせない。

```json
{ "explanation": "string (optional)", "plan": [{ "step": "string", "status": "pending | in_progress | completed" }] }
```

- 形は Codex CLI の `update_plan` に揃え（`openai/codex` の `3026a8e` の `codex-rs/core/src/tools/handlers/plan_spec.rs`、`codex-rs/protocol/src/plan_tool.rs`）、毎回、計画の全体を送らせる。結果の文は `Plan updated.` だけとする（Codex は `Plan updated`）。理由: 計画は会話の中の呼び出しの引数として残るので、`benitoiteh` は計画の状態を持たずに済む。再開と fork でも、会話と同じに残る。
- `status` は `pending`・`in_progress`・`completed` のどれかとし、ほかの値、空の `step`、二つ以上の `in_progress` は、誤りとして返す。Codex は「一度に一つ」を説明に書くだけで検査しないが、試作は検査する。理由: 進めている段の分からない計画を残さない。引数の型に列挙を持たないので、値は説明の文に書き、`benitoiteh` の側で確かめる。
- ファイルにもプロセスにも触れないので、確認もサンドボックスも要らない。制限モード（restricted mode）でも、Benitoite 以外の言語の処理系を起動する道筋を増やさない。並べて実行はしない。
- 画面には、`explanation` の後に、各段を `[x]`（済み）・`[>]`（進行中）・`[ ]`（未着手）の印を付けた行で示す。段の文の改行と空白は一つの空白に揃える。

### 出力の切り詰め

【決定】道具（tool）の結果を LLM に返す量の規則は次のとおりとする。値は Pi の既定（2,000 行か 50 KiB）を元にした（[先行事例](../08-appendix/08-01-prior-art.md)）。

| 道具（tool） | 残す側 | 上限 |
|---|---|---|
| `read`・`benitoite_reference` | 先頭 | 2,000 行か 50 KiB |
| `bash` | 末尾 | 2,000 行か 50 KiB |
| `benitoite_run`・`benitoite_scratch` | 末尾（標準出力と標準エラー出力それぞれ） | 1,000 行か 25 KiB |
| `benitoite_test` | 失敗したテストの出力の末尾（`stdout`・`stderr` の欄それぞれ） | テストごとに 100 行か 4 KiB |
| `grep` | 先頭 | 100 件か 50 KiB（一行 500 文字） |
| `glob` | 先頭 | 500 件 |
| `benitoite_check` ほかの診断 | 先頭（`error` を先に） | 20 件 |

- 切り詰めたときは、切り詰めたことと続きを得る方法を、結果の末尾に一行で書く。
- 【決定】`benitoite_test` の上限（2026-10-17 に設計者が承認した）をテストごとに小さくするのは、失敗したテストが多いと出力が重なるからである。失敗の理由と位置は、この上限と別に示す。
- 子プロセスを起動する道具（tool）は、子プロセスが終わるまで出力を読み続け、メモリに保つ量、`spill/` への保存、LLM に返す量を別々に限る。LLM に返す末尾は、受け取りながら末尾だけを保つ形で、本当の出力の末尾にする。`spill/` には一つの出力について 16 MiB まで書き、超えた分は書かずに、書いた量と捨てた量をファイルの末尾と結果の印に示す。印の `Full output` は、すべてを書けたときだけ使い、書けなかったときは `Partial output (first X of Y bytes)` とする。理由: 受け取りの上限で読むのをやめると、本当の末尾（失敗の理由や集計）が失われ、子プロセスがパイプの書き込みで止まる。
- `bash`・`benitoite_run`・`benitoite_test` の出力は、セッションのディレクトリの `spill/` に書く。`read` は、どのモードでもこのディレクトリを読める。子プロセスにはこのディレクトリへの書き込みを許さない。
- 【決定】`benitoite_run` と `benitoite_test` が `spill/` に書くのは、処理系の出力のうち、診断として読まなかった標準エラー出力の行と、`benitoite_test` ではテストの結果として読まなかった標準出力の行だけとする。診断の行とテストの結果の行は書かない。そのため、`benitoite_test` がテストごとの `stdout`・`stderr` の欄を切り詰めたときは、続きを得る方法を示さず、`[Showing last lines A-B of N of this test's output.]` だけを付ける。理由: 診断とテストの結果の行は、`benitoiteh` が読まないファイル（`.env.bnt` など）の識別子、表明の値、出力を含みうる。結果の本文では件数だけにしても（[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「終了状態と診断の受け渡し」）、行のまま `spill/` に書けば、LLM が `read` で読めてしまう。
- どの道具（tool）の結果も、上の規則の後になお 64 KiB を超えるときは、先頭と末尾を残して中ほどを除き、除いた量を示す。
- 【決定】一つのセッションの `spill/` と巻き戻し（rewind）の記録（`objects/`）の合計の大きさの上限は 1 GiB、すべてのセッションの合計は 10 GiB とする（2026-10-17 に設計者が決めた）。上限に達したら、黙って古い記録を消さず、それ以上を書かないことと、そのことを結果と画面に示す。

### 読まないファイル

【決定】`read`・`glob`・`grep` は、次のファイルを既定で読まない（一覧に出さない）。

- `.env` と `.env.*`（`.env.example` と `.env.sample` を除く）
- 秘密鍵と証明書の形の名前（`*.pem`・`*.key`・`*.p12`・`*.pfx`・`id_rsa*`・`id_ecdsa*`・`id_ed25519*`）
- `.ssh/`・`.gnupg/`・`.aws/`・`.netrc`・`.git-credentials`
- `.git/` の中
- `benitoiteh` の設定のディレクトリと、データのディレクトリ（今のセッションの `spill/` を除く。[CLI と設定ファイル](../05-interface/05-01-cli.md)の「データの置き場所」）

除外の一覧は、利用者の設定で足せる。プロジェクトの設定では減らせない（docs/todo の TODO-138）の見立てを引き継ぐ。

制限モード（restricted mode）では、この規則が LLM の読める範囲を限る。制限モード（restricted mode）のサンドボックスも、プロジェクトの中のこの名前のファイルを、根から 3 段まで子プロセスに読ませない（[OS のサンドボックス](../03-safety/03-02-sandbox.md)の「制限モードの方針」）。処理系の診断を LLM に返すときも、この規則に当たるファイルの診断は文で示さず、件数だけを示す（[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「終了状態と診断の受け渡し」）。通常モード（normal mode）では、`bash` で同じファイルを読めるので、この規則は誤って読むことを減らすためのものであり、保証ではない（[セキュリティモデル](../03-safety/03-01-security-model.md)の「通常モードで保証すること」）。
