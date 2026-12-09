# 文書

設計書、実装プラン、共通の作業手順を次の場所に置く。設計の判断は設計書に、実装した範囲と評価の状態は実装プランと評価の記録に書く。試作は制限モードと通常モード、三つの提供者のアダプタ、OS のサンドボックス、確認、ACP、セッションの記録と再開、圧縮、評価の道具まで実装し、評価の一部が残っている。未決と要検証の事項は、非公開の TODO の台帳（docs/todo）で `TODO-nnn` として管理する。

| 場所 | 内容 |
|---|---|
| [design/](design/README.md) | 試作の設計書（英語版。正）、未実装の案 |
| [ja/design/](ja/design/README.md) | 設計書の日本語の訳 |
| [plan/](plan/README.md) | 試作の実装プラン、作業の状態、検査の結果 |
| [workflow/](workflow/README.md) | 共通依頼文、作業文書の雛形、文書構成の対応表 |
| [評価の道具](../tools/skill-eval/README.md) | 評価の走らせ方と結果 |
| [性能の測定](../tools/perf/README.md) | 実行ファイルの大きさ、起動と応答の処理の測定 |

Benitoite のリリースから取り込んだ文書は `assets/benitoite/` に置き、[Imported documents and versions](design/04-benitoite/04-01-benitoite-integration.md#imported-documents-and-versions)で出典を管理する。
