# 設計書

> この文書は、[英語版](../../design/README.md)（`docs/design/README.md`）の日本語の訳である。訳の元: 英語版 `docs/design/README.md`（blob `b7fd5f8a4bd055ca404d50391499ba5e7a276318`）。英語版を正とし、食い違うときは英語版に従う。

関数型スクリプト言語 [Benitoite](https://github.com/tecogonaz0439/Benitoite)（ベニトアイト）の、独自のエージェントハーネス（agent harness）の試作 `benitoiteh` の設計書である。試作は Rust で書き、Benitoite の処理系（`benitoite`）とは別のプログラムとする。

試作は、制限モード（restricted mode）と通常モード（normal mode）、三つの提供者（provider）のアダプタ（adapter）、OS のサンドボックス（OS sandbox）、確認、対話の画面と非対話（non-interactive）の実行、ACP（Agent Client Protocol）、セッション（session）の記録と再開、圧縮（compaction）、評価の道具（tool）まで実装した。圧縮（compaction）の評価と、計画の道具（tool）の採否は残っている（[実装プランと作業の状態](../../plan/README.md)）。本設計書は、試作の実装と照合し、実装した内容だけを書いている（AGENTS.md の「設計の段階と試作の後」）。実装していない案は [proposals.md](proposals.md) に置く。未決と要検証の事項は、非公開の TODO の台帳（docs/todo）で `TODO-nnn` として管理し、本文からは「（docs/todo の TODO-nnn）」と書いて引く。台帳へリンクしない。

設計の前提にした Benitoite の版は `v0.0.15` である。`v0.0.5` を前提に書き、2026-10-17 に `v0.0.6` に、2026-10-18 に `v0.0.7` に合わせて見直し、2026-10-27 に設計者の指示で `v0.0.12` へ更新し、2026-12-05 に `v0.0.14` へ、2026-12-09 に `v0.0.15` へ更新した。評価の道具（tool）だけは、2026-10-18 に `v0.0.8` から写した（[出典](../../../tools/skill-eval/SOURCE.md#写した元)）。

## 構成と読み方

- `00-overview/` は、目的、全体像、段階、用語である。最初に[目的と設計原則](00-overview/00-01-goals.md)を読む。
- `01-agent/` は、エージェントとしての振る舞い（ループ、モード、道具（tool）、文脈（context）、セッション）を定める。
- `02-providers/` は、LLM の提供者（provider）との通信を定める。
- `03-safety/` は、脅威モデル、OS のサンドボックス（OS sandbox）、利用者の確認を定める。
- `04-benitoite/` は、Benitoite の処理系との連携を定める。
- `05-interface/` は、CLI、設定ファイル、対話の画面を定める。
- `06-impl/` は、クレートの構成と性能の目標を定める。
- `07-quality/` は、テストと評価（evaluation）を定める。
- `08-appendix/` は、参考にしたハーネス（harness）の調査、Benitoite の事前検討（pre-study）との対応、外部のレビューの記録である。
- 本文には現在の決定を書き、判断の理由を決定の直後に「理由: 〜。」として短く添える。
- 未決と要検証の事項は、非公開の TODO の台帳（docs/todo）で `TODO-nnn` として管理し、本文からは「（docs/todo の TODO-nnn）」と書いて引く。台帳へリンクしない。
- 実装していない案は [proposals.md](proposals.md) で管理する。

Benitoite の設計書と事前検討（pre-study）へのリンクは、`v0.0.15` のタグを指す GitHub の URL で書く。前の版のタグは公開していないので、前の版についての事実（「`v0.0.6` の時点で」など）の出典も、リンク先のファイルでその事実が成り立つときは `v0.0.15` を指し、成り立たないときはリンクを外して当時のパスを本文に残す。本文にはその版を書く。Benitoite の docs/todo（非公開）の項目も、本文からは「（docs/todo の TODO-nnn）」と書いて引く。

## 凡例

- 【決定】設計者と合意した
- 【方針】暫定の既定路線。設計者の確認を待つか、試作で確かめてから【決定】にする
- 【未決】選択肢を検討中。本文には置かず、非公開の TODO の台帳（docs/todo）の項目にする
- 【要検証】試作・実測・一次資料の確認が要る。本文には置かず、非公開の TODO の台帳（docs/todo）の項目にする

章の状態は「草稿」「確定」の二段階で、各章の冒頭に記す。「確定」は、その章を実装と照合したことを示す。【方針】の印が残る章でも、実装と照合してあれば「確定」とする。【方針】は設計者の確認を待つ。各章の冒頭の「未決事項」には、その章が本文で参照する未決・要検証の項目を挙げる。本文はほかの章の項目にも触れる。

## 目次

### 概要（`00-overview/`）

| 章 | 範囲 | 状態 |
|---|---|---|
| [目的と設計原則](00-overview/00-01-goals.md) | 目的、事前検討（pre-study）との関係、範囲、性能の目標、設計原則 | 確定 |
| [全体像](00-overview/00-02-architecture.md) | プロセスの構成、データの流れ、状態の置き場所 | 確定 |
| [ロードマップ](00-overview/00-03-roadmap.md) | 進め方、段階と完了条件、作業の分担、試作の後の判断 | 確定 |
| [用語集](00-overview/00-04-glossary.md) | 本設計書で使う術語 | 確定 |

### エージェント（`01-agent/`）

| 章 | 範囲 | 状態 |
|---|---|---|
| [エージェントのループ](01-agent/01-01-agent-loop.md) | 番（turn）の流れ、道具（tool）の実行、割り込み、取り消し、やり直し、上限、繰り返しの検出、イベント | 確定 |
| [モード](01-agent/01-02-modes.md) | 制限モード（restricted mode）と通常モード（normal mode）、三層の守り、モードの選び方 | 確定 |
| [道具](01-agent/01-03-tools.md) | 道具（tool）の形と共通の規則、モードごとの一覧、各道具（tool）、出力の切り詰め、読まないファイル | 確定 |
| [文脈の管理](01-agent/01-04-context.md) | 文脈の構成、システムプロンプト、Skill の置き方、指示のファイル、見積もり、圧縮（compaction）、推論の内容（reasoning content） | 確定 |
| [セッション](01-agent/01-05-sessions.md) | 記録、再開、巻き戻し（rewind）、一時ディレクトリ（session temp directory） | 確定 |

### 提供者（`02-providers/`）

| 章 | 範囲 | 状態 |
|---|---|---|
| [提供者の層](02-providers/02-01-provider-layer.md) | 共通の形（common model）、三つのアダプタ（adapter）、機能の表、認証の情報、HTTP | 確定 |

### 安全（`03-safety/`）

| 章 | 範囲 | 状態 |
|---|---|---|
| [セキュリティモデル](03-safety/03-01-security-model.md) | 信頼、守るもの、信頼の境界、モードごとの保証、保証しないこと | 確定 |
| [OS のサンドボックス](03-safety/03-02-sandbox.md) | 対応する OS、掛け方、方針、制限モード（restricted mode）で実行を許すプログラム、通常モード（normal mode）の方針 | 確定 |
| [利用者の確認](03-safety/03-03-approval.md) | 制限モード（restricted mode）の確認、一時的なスクリプト（scratch script）、通常モード（normal mode）の承認の方針（approval policy）、非対話（non-interactive） | 確定 |
| [秘密の入力](03-safety/03-04-secrets.md) | 秘密を LLM に通さない原則、既存の仲介役の利用、`benitoiteh` による仲介、処理系のエフェクト、MCP を使わない理由 | 確定 |

### Benitoite（`04-benitoite/`）

| 章 | 範囲 | 状態 |
|---|---|---|
| [Benitoite の処理系との連携](04-benitoite/04-01-benitoite-integration.md) | 処理系の見つけ方と機能の確かめ、Skill の文書の得方、起動、診断、実行の前の検査の報告（inspection report）、参照の文書 | 確定 |

### 画面と CLI（`05-interface/`）

| 章 | 範囲 | 状態 |
|---|---|---|
| [CLI と設定ファイル](05-interface/05-01-cli.md) | コマンドライン、終了状態、`exec` の出力、設定ファイル、データの置き場所 | 確定 |
| [対話の画面](05-interface/05-02-tui.md) | 画面の構成、出力、入力の操作、確認の画面（confirmation screen）、`/` のコマンド | 確定 |
| [ACP（エディタとの連携）](05-interface/05-03-acp.md) | `benitoiteh acp` の信頼の境界、JSON-RPC のメソッド、イベントと確認の受け渡し | 確定 |

### 実装（`06-impl/`）

| 章 | 範囲 | 状態 |
|---|---|---|
| [クレートの構成](06-impl/06-01-crate-structure.md) | モジュール、スレッド、依存の基準と候補、ビルドの設定、lint | 確定 |
| [性能](06-impl/06-02-performance.md) | 目標、測り方、速さのための作り | 確定 |

### 品質（`07-quality/`）

| 章 | 範囲 | 状態 |
|---|---|---|
| [テスト](07-quality/07-01-testing.md) | 原則、持ち主の境界、模擬の提供者（provider）、文の固定、安全の性質のテスト | 確定 |
| [評価](07-quality/07-02-evaluation.md) | 課題、比べる相手、評価の規模と費用の上限、測る項目、評価で決める選択肢、M の段の条件と結果、評価の手順 | 確定 |

### 付録（`08-appendix/`）

| 章 | 範囲 |
|---|---|
| [先行事例](08-appendix/08-01-prior-art.md) | Codex CLI、Pi Coding Agent、DeepSeek Harness の調査と、採ったもの・採らなかったもの |
| [事前検討との対応](08-appendix/08-02-pre-study-mapping.md) | Benitoite の ADR 0194・0340〜0348 と事前検討（pre-study）の項目の扱い |
| [外部のレビューの記録](08-appendix/08-03-external-review.md) | 外部のレビューの指摘と、指摘ごとの扱い |
| [Linux のサンドボックスの検討の記録](08-appendix/08-04-linux-sandbox.md) | Linux で守る場所（protected paths）と読ませない場所を実現する形の検討と、ほかのハーネス（harness）の作り |

### 未実装の案

- [未実装の案の一覧](proposals.md)
