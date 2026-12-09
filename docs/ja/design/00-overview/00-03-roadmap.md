# ロードマップ

> この文書は、[英語版](../../../design/00-overview/00-03-roadmap.md)（`docs/design/00-overview/00-03-roadmap.md`）の日本語の訳である。訳の元: 英語版 `docs/design/00-overview/00-03-roadmap.md`（blob `9f66c16570cc6e22a5421537d10193246ed7b3c4`）。英語版を正とし、食い違うときは英語版に従う。

- 状態: 確定
- 未決事項: （docs/todo の TODO-399）、（docs/todo の TODO-400）、（docs/todo の TODO-406）、（docs/todo の TODO-424）、（docs/todo の TODO-455）、（docs/todo の TODO-469）、（docs/todo の TODO-482）、（docs/todo の TODO-489）、（docs/todo の TODO-491）

## 目的と範囲

本章は、設計から試作の完了までの段階、各段階の完了条件、作業の分担、試作の後の判断の基準を定める。

## 前提

- 設計書、実装プラン、試作の実装は Codex CLI（GPT-6.1-Sol、推論の度合い high）が行う。Claude Code はオーケストレータとレビューを担当する（実装は 2026-10-17、設計書と実装プランは 2026-10-20 の設計者の指示。`AGENTS.md`）。
- Benitoite の処理系（language implementation）は、設計書と実装プランを Claude Code が作り、実装を LLM のサブエージェントが実装プランに従って行い、Claude Code がオーケストレータとしてすべての作業を確かめる形で作られた（Benitoite の AGENTS.md の「プロジェクトの概要」）。

## 仕様

### 進め方

【方針】

1. 設計書（本書）を作り、外部のレビュー（ChatGPT Pro）を受けて直す。
2. 段階ごとに、実装プラン（`docs/plan/`）を作る。実装プランは、設計書と実装プランだけを読めば実装できる粒度で書く。
3. Claude Code がオーケストレータとして、実装の作業を Codex に配る。作業ごとに git のブランチと作業ツリー（git worktree）を分け、オーケストレータが確かめてから `gamou` に取り込む。
4. 段階の完了条件を確かめたら、設計書の【方針】を、確かめた内容に合わせて【決定】に改めるか、直す。

### 段階

【方針】

| 段階 | 内容 | 完了条件 |
|---|---|---|
| P0 準備 | ワークスペースと lint の設定、`v0.0.6` からの Skill の取り込み、依存の候補の大きさの測定、要検証と未決のうち作りを左右するものの確かめ、補助のプロセス（sandbox helper）の小さな試作 | 空の実行ファイルが三つの対象の環境でビルドでき、検査を通った。補助のプロセス（sandbox helper）が、ダミーの静的なプログラムに macOS と Linux の方針を掛け、許す操作と拒む操作（実行、読み書き、外部の Unix IPC（external Unix IPC）、引き継いだファイル記述子）を確かめた。`unsafe` の要否を決めた。要る機能を一通り持つ構成の大きさを測った。要検証と未決のうち作りを左右するものの結果を設計書に反映した。Linux の制限モード（restricted mode）を試作の範囲に残した |
| P1 核 | 共通の形（common model。提供者の元の項目（native items）を含む）、`openai-chat` と `anthropic-messages` のアダプタ（adapter）、エージェントのループ、`read`・`glob`・`grep`・`write`・`edit`、`exec`、セッション（session）の記録（再開に要る記録の形を含む）、模擬の提供者（provider） | 模擬の提供者（provider）で、道具（tool）を使う一連の処理（run）が `exec` で完了し、記録と JSON Lines の出力がテストで確かめられた。提供者の元の項目（native items）が、順序と識別子を変えずに送り返されることと、ストリームの切断と出力の上限で道具（tool）を実行しないことが、テストで確かめられた |
| P2 制限モード（restricted mode） | 処理系（language implementation）との連携、`benitoite_*` の道具（tool）、実行の前の検査の報告（inspection report）の読み取り、実行の前の確認（pre-run confirmation。非対話（non-interactive）の `--allow`）、macOS と Linux の OS のサンドボックス（OS sandbox）、子孫のプロセスの後始末、書いた後の検査（check after write） | [テスト](../07-quality/07-01-testing.md)の「安全の性質のテスト」の制限モード（restricted mode）の項目（子孫のプロセスを残さないことを含む。macOS で方法がないときの代わりの扱い）が、macOS と Linux（aarch64 は `container` の中、Landlock を要するものは x86_64 の機械の podman の中。[テスト](../07-quality/07-01-testing.md)の「安全の性質のテスト」）で通った。本物の提供者（provider）で Benitoite の課題を一つ完了した（設計者の了承の後） |
| P3 通常モード（normal mode） | `bash`、通常モード（normal mode）のサンドボックス（sandbox）と承認の方針（approval policy）、`openai-responses`、プロジェクトの指示のファイル | 安全の性質のテストの通常モード（normal mode）の項目が通った |
| P4 対話と長い作業 | 対話の画面、`/` のコマンド、圧縮（compaction）、再開、巻き戻し（rewind）、`create_project`、`web_fetch`、`doctor` | 模擬の提供者（provider）で、圧縮（compaction。超過したときの圧縮（overflow compaction）を含む）と巻き戻し（rewind）と再開がテストで確かめられた。P4 で加えた主のプロセスの操作の項目を含めて、安全の性質のテストをすべて通し直した |
| P5 評価 | Benitoite の課題（task）の評価（evaluation）、通常モード（normal mode）の課題の評価、評価で決める選択肢の比較、性能の測定 | [評価](../07-quality/07-02-evaluation.md)と[性能](../06-impl/06-02-performance.md)の記録がそろい、評価で決める選択肢のうち、圧縮（compaction）の評価と計画の道具（tool）の採否を除いて決めた。圧縮（compaction）の評価は判断を後回しにし、有料の試しを待っている（docs/todo の TODO-406）。計画の道具（tool）の採否は P5 では比べず、（docs/todo の TODO-400、docs/todo の TODO-489）で決める |
| P6 試作の後の判断 | 後述の「試作の後の判断」 | 設計者が判断する |

P0 から P4 までは完了した。P5 は、圧縮（compaction）の評価と計画の道具（tool）の採否の判断を残している。圧縮（compaction）の評価は後回しにし、有料の試しを待っている（docs/todo の TODO-406）。計画の道具（tool）の採否は P5 では比べず、（docs/todo の TODO-400、docs/todo の TODO-489）で決める。

2026-10-17 に、設計者の指示で、段階の順を一部入れ替えた。処理系の `v0.0.7` の公開を待つ間に、それに依らない作業（サンドボックスの項目や通常モード（normal mode）など）を先に進めた。処理系との連携は、`v0.0.7` で処理系に加わる機能（エフェクト（effect）の報告など。[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「処理系への要望」）を使って作るので、公開を待たずに作ると作り直しになる。ほかの作業は模擬の提供者（provider）で確かめられ、待つ間に進められる。段階の完了条件は変えない。

Benitoite の評価の道具（tool）の取り込みは、使う段階まで待つ。評価の道具（tool）は P5 まで使わず、取り込んだ後に処理系の新しい版が出れば、取り込み直すことになるためである。

後回しにしていたもののうち、計画を書く道具（tool） `update_plan` は `agent.plan_tool`（既定 `false`）として加えた。git の道具（tool）と OS のキーストアは、（docs/todo の TODO-399、docs/todo の TODO-424）で扱う。Gemini の専用のアダプタ（adapter）を加えるかは、決めていない問いとする（docs/todo の TODO-491）。【決定】Sign in with ChatGPT は、評価の結果によらず加えた（2026-10-18 に設計者が決めた）。理由: API キーでは ChatGPT の購読を使えず、購読なしでは、設計者だけでなくほかの利用者にとっても使い続けにくい。【決定】利用者の Agent Skill の読み込み（[文脈の管理](../01-agent/01-04-context.md)の「利用者の Agent Skill」）も、評価の結果によらず、P6 の前に加えると決めた（2026-10-19 に設計者が決めた）。理由: Benitoite で書いた道具（tool）を Skill として配り、LLM に使わせられることは、試作の後の判断の材料になる。【決定】セッションの木（会話を枝分かれさせて保ち、前の時点から別の枝を始めること）と、画像のファイルを読むこと（[道具](../01-agent/01-03-tools.md)の「read」。画像の読み取りと、上限を超える PNG と JPEG の縮小を実装した）も加えると決めた（2026-10-19 に設計者が決めた）。【決定】Agent Plugins 1.0 のプラグインの Skill の部品の読み込み（[文脈の管理](../01-agent/01-04-context.md)の「Agent Plugins のプラグイン」）も加えると決めた。MCP サーバの部品は将来の対応とする（2026-10-19 に設計者が決めた）。この扱いは（docs/todo の TODO-482）で決める。【決定】セッションの木と画像のファイルを読むことの二つと、秘密の入力の段 1・段 2（[秘密の入力](../03-safety/03-04-secrets.md)。段 1 は（docs/todo の TODO-469）で扱う）、Sign in with ChatGPT は、どれも P6 の前に加えると決めた（2026-10-19 に設計者が決めた）。

### 作業の分担

【方針】

- 設計書、実装プラン、実装と、それらの更新は Codex が行う。オーケストレータ（Claude Code）は作業を配り、点検、検査、レビュー、取り込みを行う（2026-10-20 の設計者の指示）。レビューには Codex を使わない。
- 実装は、実装プランの作業ごとに Codex CLI（GPT-6.1-Sol、推論の度合い high）が行う。作業ごとに新しい Codex のセッションを起こし、作業ツリーの中だけを書ける形（`workspace-write`）で動かす。同時に動かすのは一つとする（2026-10-17 の設計者の指示）。
- 実装のために Codex を起動する前に、Claude Code が作業の文書を設計書と既存のコードに突き合わせて点検する。理由: 文書の食い違いで Codex が止まると、使用量が無駄になる（Benitoite の処理系の改造で得た運用）。
- 本物の LLM の API を呼ぶ確かめと評価は、設計者の了承を得てから行う。

### 試作の後の判断

試作を終えたら、設計者が試作の結果を判断する。判断の材料は、[proposals.md](../proposals.md) の「P6 で報告する点」に置く。【決定】処理系は自前のエージェントハーネス（agent harness。`benitoite agent`）を持たず、`benitoiteh` がその役を担う（2026-12-07 に設計者が決めた）。ハーネス（harness）は処理系（language implementation）にマージせず、リポジトリと配る実行ファイルは、次の【決定】のとおり分けたままとする。

【決定】処理系とハーネス（harness）は別のリポジトリとし、配る実行ファイルもまとめない。別のリポジトリとすることは 2026-10-20 に、配る実行ファイルをまとめないことは 2026-11-05 に決めた。`benitoiteh` は別の実行ファイルのままとする。理由: リポジトリを一つに統合しないので、一つの実行ファイルにまとめる前提がない。マージの形の候補と代償は proposals.md「P6 で報告する点」に検討の記録として置く。

### サーバモードの実装の後の見直し

サーバモード（server mode）と実行時の権限制御が実装された後の見直しの内容は、[proposals.md](../proposals.md) の「サーバモードの実装の後の見直し」に置く（docs/todo の TODO-455）。
