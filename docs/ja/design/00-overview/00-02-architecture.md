# 全体像

> この文書は、[英語版](../../../design/00-overview/00-02-architecture.md)（`docs/design/00-overview/00-02-architecture.md`）の日本語の訳である。訳の元: 英語版 `docs/design/00-overview/00-02-architecture.md`（blob `901456f06516d2cac2109cf1e4127e9fb7ab0e9f`）。英語版を正とし、食い違うときは英語版に従う。

- 状態: 確定
- 未決事項: なし

## 目的と範囲

本章は、`benitoiteh` を構成する部分と、それらの間のデータの流れを示す。各部分の詳細は、表に示す章で定める。

## 前提

- モードは[モード](../01-agent/01-02-modes.md)で、道具（tool）は[道具](../01-agent/01-03-tools.md)で定める。
- スレッド（thread）の構成とモジュール（module）の分け方は[クレートの構成](../06-impl/06-01-crate-structure.md)で定める。

## 仕様

### プロセスの構成

```text
利用者の端末 / ACP のクライアント（T3Code など）
   │ 入力・確認の答え / 画面・JSON-RPC
   ▼
benitoiteh（主のプロセス。信頼する）
   ├─ 対話の画面（05-02）・exec の出力（05-01）・ACP（05-03）
   ├─ エージェントのループ（01-01）
   │    ├─ 文脈の管理（01-04）── セッションの記録（01-05）
   │    ├─ 提供者の層（02-01）──── HTTPS ───▶ LLM の提供者
   │    ├─ 通信の中継（03-02）──── HTTPS ───▶ 許したドメイン（通常モードの network = "proxy"、制限モードの Http.Connect）
   │    └─ 道具（01-03）
   │         ├─ read / glob / grep / write / edit / web_fetch（主のプロセスの中で実行。画像の read は、上限を超える PNG・JPEG を縮小するときだけ __image を起動）
   │         └─ 子プロセスを起動する道具 ── 利用者の確認（03-03）
   │                 │
   │                 ▼
   │        サンドボックスを掛ける（03-02）
   │          macOS: benitoiteh __session -- /usr/bin/sandbox-exec -p <方針> -- …
   │          Linux: bubblewrap … -- benitoiteh __sandbox <方針> -- …（Landlock・seccomp を掛けて exec）
   │                 │
   │                 ▼
   │        子プロセス（信頼しない内容を動かす）
   │          制限モード: benitoite check / run / test / package update（04-01）
   │          通常モード: bash -c <コマンド>
   └─ 処理系の版の確かめ（起動のとき一度。04-01）
```

図は主な経路だけを示す。`__image` は、画像の read が上限を超える PNG・JPEG を縮小するときだけ起動し、サンドボックス（sandbox）の中で動く。`benitoite_check`・`benitoite_explain`・`benitoite_reference` に加えて、制限モード（restricted mode）の `write`・`edit` の書いた後の検査（check after write。`benitoite_check::after_write`）も、処理系（language implementation）を確認なしで起動する（[道具](../01-agent/01-03-tools.md)）。

- 主のプロセスはサンドボックス（sandbox）の外で動く。主のプロセスが行うファイルの読み書きは、道具（tool）の規則（パスの範囲、`.bnt` の制限、読まないファイル）で限る。LLM の道具（tool）の呼び出し（tool call）だけでなく、子プロセスの出力（診断（diagnostic）の位置）や記録（巻き戻し（rewind）の一覧）を元に主のプロセスが行う操作も、同じ規則で限る（[道具](../01-agent/01-03-tools.md)の「道具の定義の共通の規則」）。`benitoiteh` 自身のデータ（セッション（session）の記録など）の読み書きは、道具（tool）の操作と分けて扱う。
- 子プロセスとその子孫は、サンドボックスの方針（sandbox policy）の範囲でだけ動く。制限モード（restricted mode）では、子孫が起動できるプログラムも限る。

### 一連の処理のデータの流れ

1. 利用者が依頼（request）を入力する。対話の画面が、エージェント（agent）のスレッドへ送る。
2. エージェントのループが、文脈（context。システムプロンプト（system prompt）、道具（tool）の定義、環境の情報、会話）を組み立て、提供者（provider）の層へ要求を渡す。
3. 提供者（provider）の層のアダプタ（adapter）が、共通の形（common model）を提供者（provider）の要求に変えて送り、ストリームを共通の形（common model）のイベントに変えて返す。イベントは画面とセッション（session）の記録にも流れる。
4. 応答に道具（tool）の呼び出し（tool call）があれば、エージェントのループが検証し、並べてよいものを並べて実行する。確認（confirmation）が要るものは、画面に確認を求めて答えを待つ。
5. 子プロセスを起動する道具（tool）は、サンドボックスの方針（sandbox policy）を作り、子プロセスを起動し、出力を受け取って切り詰める。
6. 道具（tool）の結果を会話に加え、2 に戻る。LLM が道具（tool）を呼ばずに応答を終えたら、一連の処理（run）を終える。

### 状態の置き場所

| 状態 | 置き場所 | 圧縮（compaction）で失われるか |
|---|---|---|
| 会話 | エージェントのループのメモリと、セッションの記録 | 古い側が要約に置き換わる |
| 確認したエフェクト（effect）、許可したコマンドとドメイン | 確認（confirmation）の記録（セッションのメモリと記録） | 失われない |
| 読んだファイルの版 | 道具（tool）の実行器のメモリ | 失われない |
| 検査と修正の回数（check-fix count） | エージェントのループのメモリ | 失われない |
| 巻き戻し（rewind）の記録 | セッションのディレクトリの `objects/` と時点の一覧 | 失われない |
| 切り詰めた出力（一つの出力について 16 MiB まで） | セッションのディレクトリの `spill/` | 失われない |
