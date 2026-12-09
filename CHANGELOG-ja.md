# 変更履歴

> この文書は、[英語版](CHANGELOG.md)（`CHANGELOG.md`）の日本語の訳である。訳の元: 英語版 `CHANGELOG.md`（blob `ff4f02cc1694a68f9cf456957bac05da237969a8`）。英語版を正とし、食い違うときは英語版に従う。

この文書は、`benitoiteh` の利用者に見える変更を記す。版の番号は Benitoite の処理系の版の番号と合わせ、各リリースはその版の処理系を前提にする。各節の見出しには、コードネームも示す。コードネームは、既定のブランチの名前の先頭を大文字にしたもの（`Gamou`）である。

## 0.0.15 (Gamou)

初回の公開のリリースである。ソースだけのリリースであり、ビルド済みの実行ファイルは配らない。0.0.15 以降の Benitoite の処理系を前提とし、`--version=json` の `formats` の条件は[「必要な環境」](README-ja.md#必要な環境)に書く。

### モード

`benitoiteh` には二つのモードがある。

- **制限モード（restricted mode）** は、LLM に許す操作を、`.bnt` ファイルの書き込み、Benitoite のスクリプトの検査と実行、プロジェクトの中のファイルの読み取りに限る。プロジェクトの作成、ウェブのページの取得、根の `package.bnt` の書き込みも行える。プロジェクトの作成、`package.bnt` の書き込み、利用者の設定の一覧にないドメインの取得は確認の対象になる。シェルの道具（tool）を持たず、Benitoite 以外の言語の処理系を起動できない。Benitoite の検査、実行、テスト、一時的なスクリプト（scratch script）、依存の記録の更新、診断の説明、参照の文書のための道具（tool）を提供する。
- **通常モード（normal mode）** は、OS のサンドボックス（OS sandbox）の中で、シェルとファイルの編集の道具（tool）を提供し、Benitoite の検査、診断の説明、参照の文書のための道具（tool）も提供する。
- モードは起動のときに選び、セッション（session）の間は変えられない。利用者の設定の `default_mode` が別のモードを指さない限り、制限モード（restricted mode）が既定である。[モード](docs/ja/design/01-agent/01-02-modes.md)を参照。

### Benitoite の処理系との連携

- `benitoiteh` は `benitoite` の実行ファイルを見つけ、使う前に版と `--version=json` の `formats` を確かめる。
- 処理系から同梱の Skill を取得し、実行の前の検査の報告（inspection report、`check --report=json`）から宣言されたエフェクト（effect）を取って、実行の前の確認（pre-run confirmation）、サンドボックスの方針、`--allow-effects` に使う。
- 処理系の終了状態と診断を LLM に渡し、参照の文書と診断の説明の道具（tool）を提供する。[Benitoite の処理系との連携](docs/ja/design/04-benitoite/04-01-benitoite-integration.md)を参照。

### 提供者

- `anthropic-messages`、`openai-responses`、`openai-chat` の三つのアダプタ（adapter）がある。Anthropic Messages API、OpenAI Responses API、OpenAI Chat Completions API と、互換の口を扱う。
- 提供者（provider）の層は、ストリーミング、道具（tool）の呼び出し、推論の内容（reasoning content）、道具（tool）の結果の中の画像、トークンの使用量、終わりの理由を扱い、提供者（provider）が対応するときはプロンプトのキャッシュ（prompt cache）を使う。
- `kind = "openai-responses"` と `auth = "chatgpt"` を設定し、`benitoiteh login chatgpt` を実行すると、ChatGPT の購読のプランを使える。提供者（provider）の設定では、アダプタ（adapter）、モデル、ベースの URL、推論の深さ、API キーの参照を選ぶ。[提供者の層](docs/ja/design/02-providers/02-01-provider-layer.md)を参照。

### サンドボックスと承認

- 道具（tool）が起動する子プロセスには、OS のサンドボックス（OS sandbox）を掛ける（macOS は Seatbelt、Linux は bubblewrap、Landlock、seccomp）。制限モード（restricted mode）は、これを掛けられないときは起動を拒み、通常モード（normal mode）でコマンドをサンドボックスなしで動かすのは、利用者が `danger-full-access` を選んだとき、サンドボックスを掛けられない環境で `--no-sandbox` を指定したとき、または `escalate` を承認したときだけである。
- 制限モード（restricted mode）では、宣言されたエフェクト（effect）がセッション（session）で確認した範囲を超えるときに、スクリプトの実行の前に確認し、自動で実行する範囲に収まる一時的なスクリプト（scratch script）は確認なしで動く。
- プロジェクトの作成、利用者の設定の一覧にないドメインの取得、`package.bnt` の更新、`.agents` への書き込みも確認の対象になる。
- 通常モード（normal mode）の既定は、`workspace-write` のサンドボックス、`on-request` の承認の方針（approval policy）（`exec` では `never`）、ネットワークを使わないことである。既定では、サンドボックスの外に出る要求だけを確認する。
- プロジェクトの Skill、プラグイン、雛形、およびプロジェクトの設定ファイルの `model` は、プロジェクトの信頼（project trust）を得たときだけ使う。
- 秘密の入力は、パスワードとパスフレーズについて、対話の通常モード（normal mode）で、サンドボックスの外での実行を承認されたコマンドと `danger-full-access` のコマンドに対してだけ仲介し、答えは LLM の文脈、道具（tool）の結果、セッション（session）の記録に入れない。
- 通信の中継（network relay）が接続先を限るのは、`[normal] network = "proxy"` と、`Http.Listen` を含まず `Http.Connect` を確認した制限モード（restricted mode）の実行だけである。`network = true` と `Http.Listen` は、すべての IP の通信を許す。
- 守る場所（protected paths）は、サンドボックスの中から `.git`、`.benitoiteh`、`.agents` への書き込みを防ぐ。守る範囲は Linux では狭く、`.agents` への書き込みは `write` と `edit` の道具（tool）で呼び出しごとに確認の対象になる。
- [セキュリティモデル](docs/ja/design/03-safety/03-01-security-model.md)と README の[「セキュリティの範囲」](README-ja.md#セキュリティの範囲)に、例外と限界を書く。

### インターフェース

- 対話の画面は、応答をストリーミングで示し、状態の行を示し、枠の中の確認の画面（confirmation screen）で確認を求め、秘密の入力を受け付け、`/` で始まるコマンドを提供する。
- 設定の `[tui] submit = "ctrl-enter"` で、入力欄の Enter を改行に、Ctrl+Enter と Ctrl+J を送信にできる（既定は Enter で送る）。[対話の画面](docs/ja/design/05-interface/05-02-tui.md)の「入力の操作」を参照。
- `benitoiteh exec` は、一つの依頼（request）を非対話（non-interactive）で処理し、終了状態、標準出力と標準エラー、または JSON Lines（`--json`）で結果を伝える。
- `benitoiteh acp` は、エディタとの連携のために、標準入出力の上の ACP（JSON-RPC 2.0）で対話する。
- `benitoiteh doctor`、`sessions`、`login`、`logout` は、処理系、OS のサンドボックス（OS sandbox）、提供者（provider）の設定の確認、セッション（session）の一覧、ChatGPT の認証を支える。[CLI と設定ファイル](docs/ja/design/05-interface/05-01-cli.md)、[対話の画面](docs/ja/design/05-interface/05-02-tui.md)、[ACP（エディタとの連携）](docs/ja/design/05-interface/05-03-acp.md)を参照。

### セッションと文脈

- セッション（session）は JSON Lines で記録し、`--resume` と `--continue` で再開できる。`/rewind` で巻き戻し（rewind）ができ、`/fork` で枝を複製でき、`/export` で書き出せる。セッションの木は、一つの記録の中に枝を保つ。
- 文脈の管理は、プロジェクトの指示のファイル（通常モード（normal mode）だけ）、利用者とプロジェクトの Agent Skill、プラグインを読み、文脈の大きさを見積もる。
- 圧縮（compaction）は、古い側の文脈を要約に置き換える。提供者（provider）が文脈の超過を返したときは、超過したときの圧縮（overflow compaction）を行う。推論の内容（reasoning content）は、それを作った送り先（destination）にだけ送り返す。[セッション](docs/ja/design/01-agent/01-05-sessions.md)と[文脈の管理](docs/ja/design/01-agent/01-04-context.md)を参照。

### 評価の道具

- 評価の道具（tool）は、Benitoite の課題、通常モード（normal mode）の課題、安全の性質の課題を扱い、同じ課題でハーネス（harness）を比べる。
- テストは模擬の提供者（provider）を使う。評価の道具（tool）は、試行の課題の結果と指標を記録する。
- 測定の道具（tool）は、実行ファイルの大きさと速さを扱う。[テスト](docs/ja/design/07-quality/07-01-testing.md)、[評価](docs/ja/design/07-quality/07-02-evaluation.md)、[性能](docs/ja/design/06-impl/06-02-performance.md)を参照。

`benitoiteh` は試作であり、既知の限界と未実装の案は[未実装の案](docs/ja/design/proposals.md)にある。
