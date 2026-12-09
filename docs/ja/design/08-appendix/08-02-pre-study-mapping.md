# 事前検討との対応

> この文書は、[英語版](../../../design/08-appendix/08-02-pre-study-mapping.md)（`docs/design/08-appendix/08-02-pre-study-mapping.md`）の日本語の訳である。訳の元: 英語版 `docs/design/08-appendix/08-02-pre-study-mapping.md`（blob `05e2675a1ae570a8a485123de9ec72940f5cbb0a`）。英語版を正とし、食い違うときは英語版に従う。

本付録は、Benitoite の事前検討（pre-study）の決定と未決事項が、試作の設計でどう扱われるかを一覧にする。ADR は Benitoite の初回リリース版の設計書の写し（`v0.0.7` のタグの `docs/archive/2026-10-09-design-first-release/decisions/`。`v0.0.6` から変わっていない）を指す。表の「論点」は、Benitoite の docs/todo の項目（非公開）の題名を指す。閉じた項目の番号は残さず、開いている項目だけを「（docs/todo の TODO-nnn）」の形で引く。

扱いの欄の意味は次のとおりである。

- **引き継ぐ**: 試作でもその決定に従う。
- **改める**: 試作では別の形をとる。理由を添える。
- **当てはまらない**: 試作の条件では対象がない。
- **後で**: 試作の範囲に含めないか、評価の後に決める。

## ADR

| ADR | 決定の要点 | 扱い | 試作の章 |
|---|---|---|---|
| 0194 | TUI と自前のコーディングエージェントを作り、サーバモードを通して検査・実行する。LLM のクライアントと TUI の部品に既存の OSS を使う | 改める（サーバモードを通さない）。LLM の API のクライアントは、HTTP と TLS の OSS の上に自前のアダプタ（adapter）を作る形に改める。TUI の部品は OSS（`crossterm`）を使う | 00-01、02-01、06-01 |
| 0340 | 提供者（provider）は OpenAI 互換（Chat Completions と Responses）、Sign in with ChatGPT、Anthropic の Messages API、Gemini API。Claude の購読で自らサインインする形は候補にしない | 引き継ぐ。Sign in with ChatGPT と Gemini の専用のアダプタ（adapter）は後で（Gemini の専用のアダプタ（adapter）は、2026-12-05 に、決めていない問いとした（docs/todo の TODO-491）） | 02-01 |
| 0341 | エージェントの CLI を包むライブラリ（エージェントハーネス（agent harness）とは別の機能） | 当てはまらない | — |
| 0342 | エージェントハーネス（agent harness）はサーバモードの後。サーバモードのない版で動かす経路は作らない | 改める（サーバモードなしで動き、OS のサンドボックス（OS sandbox）を `benitoiteh` が掛ける） | 00-01、03-02 |
| 0343 | TOML の利用者単位の設定ファイル。複数の提供者（provider）、既定の提供者（provider）、オプションで切り替え。役割ごとのモデルは対象外。決まった場所に置き探さない | 引き継ぐ。サブコマンドの名前（`benitoite agent`）は改める（別の実行ファイル） | 05-01 |
| 0344 | 操作の範囲は (γ)。`.bnt` だけを書ける。プロジェクトの作成と一時的なスクリプト（scratch script）。道具（tool）の一覧。シェル・プロジェクトの外の読み書き・外部の MCP サーバを持たせない | 制限モード（restricted mode）で引き継ぐ。道具（tool）の名前と形を改め、`ask_user` を設けない。通常モード（normal mode）はシェルを持つ | 01-02、01-03 |
| 0345 | 実行の前の確認（pre-run confirmation）をハーネス（harness）の画面で受け、LLM は飛ばせない。サーバモードの承認とは別。一時的なスクリプト（scratch script）の確認なしの範囲（auto-run effects）。非対話（non-interactive）の `--allow` | 引き継ぐ。サーバモードの承認との関係は当てはまらない。確認なしの範囲（auto-run effects）に `State`・`Process.Exit`・`Log` を加え、確認なしで実行するときの読める範囲をサンドボックスで限る。非対話（non-interactive）で範囲を超えたときは LLM に理由を返す形に改める | 03-03 |
| 0346 | デーモンの通信口に直接つなぐ。道具（tool）の形を MCP の道具（tool）と揃える | 改める（処理系の CLI を起動する）。道具（tool）の形を揃える点は後で（docs/todo の TODO-401） | 04-01、01-03 |
| 0347 | `web_fetch` を加え、一覧のドメインは確認なし、ほかはドメインごとに確認。GET だけ、クッキーなし、大きさの上限 | 引き継ぐ。リダイレクトとプライベートのアドレスの規則を加える | 01-03 |
| 0348 | 巻き戻し（rewind）はプロジェクトの状態をまるごと記録して戻す。git の道具（tool）は git のライブラリで行い hooks を起動しない | 巻き戻し（rewind）は引き継ぐ（記録の形は git を使わない形）。git の道具（tool）は後で（docs/todo の TODO-399） | 01-05 |

## TODO（Benitoite の docs/todo）

| 論点 | 扱い | 試作の章 |
|---|---|---|
| 目的と作る時期 | 目的は引き継ぐ。時期は改める（ADR 0342 と同じ）。2026-12-07 に、処理系は自前のエージェントハーネス（agent harness）を持たず、`benitoiteh` がその役を担うと決めた（00-03） | 00-01、00-03 |
| TUI の画面の構成と承認の画面の関係 | 画面の構成を定める。承認の画面との関係は当てはまらない | 05-02 |
| LLM を使ったテストで要る機能 | 非対話（non-interactive）の実行と集計の記録で応える。`read_reference`（試作の `benitoite_reference`）が返す文書の差し替えは後で | 01-05、07-02 |
| 制限に残る抜け道と代償 | 言語の中の抜け道（`Process.Run`）を OS のサンドボックス（OS sandbox）で塞ぐ。許したエフェクトの中の対象の制限は後で（docs/todo の TODO-494） | 01-02、03-02 |
| 採る提供者（provider）と作りの順・使うクレート | 三つのアダプタ（adapter）を先に作る。LLM の API のクライアントのクレート（`async-openai`・`genai` など）を使わず、自前で組み立てる | 02-01 |
| 自己ホスト・クラウドの基盤・Foundation Models | 後で扱う（docs/todo の TODO-500） | — |
| 提供者（provider）に関する事実の確認 | 試作に要る範囲は、台帳の項目として扱う（docs/todo の TODO-421、docs/todo の TODO-422） | 02-01 |
| Claude Code の CLI を経由する提供者（provider） | 後で扱う（docs/todo の TODO-500） | — |
| 認証の情報の保管と表示 | キーの参照（環境変数とコマンド）と、送る内容の表示を作る。キーストアは後で（docs/todo の TODO-424） | 02-01、01-04 |
| 設定ファイルとプロジェクトごとの設定ファイル | 引き継ぐ（書ける欄を限る対策 (a)） | 05-01 |
| 操作の範囲と道具（tool）、作業の流れと文脈の管理 | 道具（tool）は引き継いで改める。検査と修正の回数（check-fix count）の上限（10 回）は引き継ぐ。圧縮（compaction）と再開は設ける | 01-01、01-03、01-04 |
| 実行の前の確認（pre-run confirmation）と非対話（non-interactive）の許可 | ADR 0345 と同じ | 03-03 |
| デーモンへの接続と道具（tool）の形 | ADR 0346 と同じ | 04-01 |
| ウェブの取得 | ADR 0347 と同じ。既定の一覧は空とする | 01-03 |
| 送る内容と秘密を含みやすいファイル（docs/todo の TODO-138） | 読まないファイルの一覧と出力の上限を定める。秘密を出力から伏せる仕組みは後で | 01-03 |
| 対話の操作 | `/` のコマンド、キャンセルを定める。入力の履歴はプロジェクトごとに残す（05-02 の「入力の操作」） | 05-02、01-01 |
| 巻き戻し（rewind）と git の操作 | ADR 0348 と同じ。記録の時点に通常モード（normal mode）の `bash` を加える | 01-05 |
