# モード

> この文書は、[英語版](../../../design/01-agent/01-02-modes.md)（`docs/design/01-agent/01-02-modes.md`）の日本語の訳である。訳の元: 英語版 `docs/design/01-agent/01-02-modes.md`（blob `6da084a814f256dd4f282a8a4afffe4378a22e43`）。英語版を正とし、食い違うときは英語版に従う。

- 状態: 確定
- 未決事項: （docs/todo の TODO-498）

## 目的と範囲

本章は、`benitoiteh` の二つのモード（制限モード（restricted mode）と通常モード（normal mode））を定義し、モードごとに LLM に与える道具（tool）、書き込める範囲、子プロセスに掛ける OS のサンドボックス（OS sandbox）、確認の規則の組み合わせを一つの表にまとめる。各項目の詳細は、[道具](01-03-tools.md)、[OS のサンドボックス](../03-safety/03-02-sandbox.md)、[利用者の確認](../03-safety/03-03-approval.md)で定める。

## 前提

- 制限モード（restricted mode）は、Benitoite の事前検討（pre-study）が採った操作の範囲（ADR 0344 の (γ)。スクリプトの作成・検査・実行と、プロジェクトの中のファイルの一覧と読み取り）に当たる。
- 通常モード（normal mode）は、事前検討（pre-study）になかったものであり、利用者の要件（一般的なハーネス（harness）と同じく振る舞うモード）による。
- モードはセッションの間変えない（[セキュリティモデル](../03-safety/03-01-security-model.md)の「モードを変える操作」）。ただし、保存したセッションを別のモードで再開することはできる。制限モード（restricted mode）のセッションを通常モード（normal mode）で再開するときは、利用者の確認を受ける（[セッション](01-05-sessions.md)の「再開」、[セキュリティモデル](../03-safety/03-01-security-model.md)の「モードを変える操作」。非対話（non-interactive）ではモードを変えない）。

## 仕様

### 制限モード

【決定】制限モード（restricted mode）は、LLM に許す操作を、Benitoite のスクリプトの作成・検査・実行と、プロジェクトの中のファイルの読み取りに限るモードである。シェルを道具（tool）として持たせず、Benitoite 以外のスクリプト言語（sh、Python など）の処理系（language implementation）を起動させない。

制限モード（restricted mode）の「Benitoite 以外の言語の処理系を起動させない」は、次の三層で守る。どれか一つが破れても、残りの層で起動を防ぐことを狙う。

1. **道具（tool）の層**。LLM に与える道具（tool）に、シェルと、任意のプログラムを起動する道具（tool）がない。書ける道具（tool）は `.bnt` のファイルにしか書けない。例外は、確認の後にプロジェクトの根の `package.bnt` を書く `benitoite_package_update` だけである（[道具](01-03-tools.md)の「モードごとの道具の一覧」）。
2. **確認の層**。スクリプトの実行の前に、`main` の宣言したエフェクト（effect。テストでは選んだテストの関数の和）を利用者に示して確認を受ける。`Process.Run`（外部コマンドの起動）を含むスクリプトは、確認の画面（confirmation screen）で強く警告する（[利用者の確認](../03-safety/03-03-approval.md)の「制限モードの確認」）。
3. **OS の層**。処理系の子プロセスに OS のサンドボックス（OS sandbox）を掛け、処理系自身と利用者の設定で許したコマンドのほかは、実行ファイルの起動を拒否する（[OS のサンドボックス](../03-safety/03-02-sandbox.md)の「制限モードで実行を許すプログラム」）。

理由: 道具（tool）の層だけでは、`Process.Run` を使うスクリプトから `sh` を起動できる。確認の層は利用者が誤って承認しうる。OS の層は、利用者が許すプログラムの設定を誤らない限り、LLM の出力と確認の誤りに依らずに働く。ほかの二層は、OS の層に達する前に止めて、利用者に理由を示すためにある。

### 通常モード

【決定】通常モード（normal mode）は、シェルのコマンドの実行とファイルの編集の道具（tool）を持つ、一般的なコーディングエージェントのハーネス（harness）として振る舞うモードである。Benitoite の検査と参照の道具（tool）も使える。

【決定】通常モード（normal mode）の既定は、プロジェクトのディレクトリ（project directory）と一時ディレクトリ（session temp directory）にだけ書け、ネットワークを使えない OS のサンドボックス（OS sandbox）の中でコマンドを動かし、その範囲を超える要求だけを利用者に確認する形とする。この既定は Codex CLI の既定（workspace-write のサンドボックスと on-request の承認）に倣う（[先行事例](../08-appendix/08-01-prior-art.md)）。理由: 既定で確認を多く求めると利用者は確認を読まずに承認するようになり、確認の意味が薄れる。サンドボックスの中の操作を確認なしで許し、外に出る操作だけを確認すれば、確認の回数を減らしつつ守るものを守れる。

### モードごとの組み合わせ

| 項目 | 制限モード（restricted mode） | 通常モード（normal mode） |
|---|---|---|
| ファイルの読み取り（道具（tool）） | プロジェクトの下と、セッションの一時ディレクトリ（session temp directory）と、切り詰めた出力の置き場所（`spill/`）だけ。読まないファイルの規則に従う | 読まないファイルの規則に従う。プロジェクトの外も読める |
| ファイルの書き込み（道具（tool）） | プロジェクトの下と一時ディレクトリ（session temp directory）の `.bnt` だけ。例外は `benitoite_package_update` が確認の後に書く根の `package.bnt` だけ | サンドボックスの方針（sandbox policy）の範囲（既定はプロジェクトの下と一時ディレクトリ（session temp directory）） |
| シェルのコマンド | なし | `bash` の道具（tool） |
| Benitoite の検査・参照 | あり | あり |
| Benitoite の実行 | 道具（tool）で行い、実行の前の確認（pre-run confirmation）を受ける | `bash` の道具（tool）で `benitoite run` を打つ。サンドボックスの方針（sandbox policy）に従う |
| 子プロセスの書き込み | 一時ディレクトリ（session temp directory）。プロジェクトの下は `File.Write` を確認したときだけ。`benitoite_package_update` の下見では、macOS は根の `package.bnt` と処理系の一時ファイルだけ、Linux は本物を変えず、段の場所 S（根として見える）に書き込みの権利を与える。読み取りだけで重ねた項目の下では通常のファイルの書き込みをマウントが止め、既存の FIFO は書き込みで開ける（S は下見の終わりに消す） | サンドボックスの方針（sandbox policy）の範囲 |
| 子プロセスのネットワーク | `Http.Connect` を確認したときは中継を通し、`Http.Listen` を確認したときは IP の通信を許す | サンドボックスの方針（sandbox policy）の範囲（既定は使えない） |
| 子プロセスが起動できるプログラム | 処理系と、利用者が許したコマンド（`Process.Run` を確認したときだけ）だけ | 制限しない |
| 確認 | 実行の前の確認（pre-run confirmation。エフェクト） | 承認の方針（approval policy。サンドボックスの外に出る要求） |
| OS のサンドボックス（OS sandbox）を掛けられないとき | 起動しない | 利用者が明示したときだけ、サンドボックスなしで動く |
| プロジェクトの指示のファイル | 読まない | 読む |

### モードの選び方

【決定】モードは起動のときのオプション（`--mode restricted` か `--mode normal`）で選ぶ。オプションを省いたときの既定は、利用者の設定ファイル（settings file）の `default_mode` に従い、設定もなければ制限モード（restricted mode）とする（[CLI と設定ファイル](../05-interface/05-01-cli.md)）。理由: 指定を忘れたときに、狭い方のモードに収まるようにする。Benitoite の事前検討（pre-study）が非対話（non-interactive）の `--allow` を省いたときに狭い範囲に収めると定めたこと（ADR 0345 の決定 4）と同じ考え方である。

プロジェクトの設定ファイルでは既定のモードを変えられない（[セキュリティモデル](../03-safety/03-01-security-model.md)の「信頼の境界」）。

### 道具の一覧を固定する理由

【決定】一つのセッション（session）の中では、LLM に見せる道具（tool）の一覧と、システムプロンプトを変えない。理由: 道具（tool）の定義とシステムプロンプトは、LLM の提供者（provider）の要求の先頭に置かれ、プロンプトのキャッシュ（prompt cache）の単位になる。セッションの途中で変えると、以後の要求でキャッシュが効かなくなり、応答の時間と費用が増える。DeepSeek Harness は同じ理由で、計画のモードでも道具（tool）の一覧を変えずに実行の側で拒否している（[先行事例](../08-appendix/08-01-prior-art.md)）。モードをセッションの間変えないことは、この性質も満たす。

【決定】実行ファイルの名前は `benitoiteh`、モードの名前は制限モード（restricted mode）と通常モード（normal mode）とし、モードは二つに限る（2026-12-05 に設計者が決めた）。制限モード（restricted mode）に、Benitoite のスクリプトから道具（tool）を呼ぶ形（DeepSeek Harness の PTC モードに当たる、スクリプトの中から `read` などを呼ぶ形）を加えるかは（docs/todo の TODO-498）で扱う。
