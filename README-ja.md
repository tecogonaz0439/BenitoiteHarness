# BenitoiteHarness

> この文書は、[英語版](README.md)（`README.md`）の日本語の訳である。訳の元: 英語版 `README.md`（blob `648eaeca7179b3133fe67bf4d14fa113b72da56f`）。英語版を正とし、食い違うときは英語版に従う。

BenitoiteHarness は、静的型付きの関数型スクリプト言語 [Benitoite](https://github.com/tecogonaz0439/Benitoite) のためのコーディングエージェントのハーネス（harness）の試作である。実行ファイルの名前は `benitoiteh` である。

試作のハーネス（harness）には、二つのモードがある。

- **制限モード（restricted mode）**: エージェントは、Benitoite のスクリプトの作成・検査・実行と、プロジェクトの中のファイルの読み取りだけを行える。シェルの道具（tool）を持たず、ほかのスクリプト言語（sh、Python など）の処理系を起動できない。確認の後には、プロジェクトの作成、ウェブのページの取得、根の `package.bnt` の書き込みも行える。
- **通常モード（normal mode）**: エージェントは、OS のサンドボックス（OS sandbox）の中で、シェルの道具（tool）とファイルの編集の道具（tool）を持ち、一般的なコーディングエージェントのハーネス（harness）と同じく振る舞う。

## 状態

これは試作である。二つのモード、三つの提供者（provider）のアダプタ（adapter）、macOS と Linux のサンドボックス、承認、対話の画面、非対話（non-interactive）の `exec`、ACP、セッション（session）の記録と再開、圧縮（compaction）、プロジェクトの Skill、評価の道具（tool）を含む。圧縮（compaction）の評価と、計画の道具（tool）の採否は残っている。[設計書](docs/ja/design/README.md)は、実装した内容だけを書いている。日本語の訳は [docs/ja/design/](docs/ja/design/README.md) にある。実装していない案は [proposals.md](docs/ja/design/proposals.md) にある。未決と要検証の事項は、非公開の TODO の台帳（docs/todo）で TODO-nnn として管理する。台帳へは、このリポジトリからリンクしない。[実装プランと作業の状態](docs/plan/README.md)と[評価のまとめ](tools/skill-eval/results/)も参照。利用者に見える変更は [CHANGELOG-ja.md](CHANGELOG-ja.md) を参照。

[文書の入口](docs/README.md)は、共通の開発の手順へリンクしている。セキュリティの報告については、[SECURITY-ja.md](SECURITY-ja.md) を参照。

## 必要な環境

- arm64 の macOS、または x86_64 か aarch64 の Linux。Windows は対象外とする。
- Rust 1.100.1（`rust-toolchain.toml` を参照）。試作はソースからビルドする。ビルド済みの実行ファイルは配らない。
- 0.0.15 以降の Benitoite の処理系（`benitoite`）で、`--version=json` の `formats` に `sourcePaths`、`importRoot`、`httpProxy` を含むもの。Linux では、処理系が静的リンクされていなければならない。`benitoiteh` は、設定ファイルの `[benitoite] path` で見つけ、なければ `PATH` で見つける。処理系を包むシェルスクリプトは使えない。
- Linux の制限モード（restricted mode）: bubblewrap 0.8.0 以降（既定は `/usr/bin/bwrap`）、Landlock の ABI 3 以降、seccomp、特権を持たない利用者の名前空間。これらがないときは、制限モード（restricted mode）は起動を拒む。確かめる内容は [OS のサンドボックス](docs/ja/design/03-safety/03-02-sandbox.md) を参照。

## ビルド

```sh
cargo build --release
```

実行ファイルは `target/release/benitoiteh` である。作業の完了前に通さなければならない検査は [テスト](docs/ja/design/07-quality/07-01-testing.md) に書いてあり、`scripts/check.sh` がそれらを走らせる。

## 設定

利用者の設定ファイルは `$XDG_CONFIG_HOME/benitoiteh/config.toml` であり、`XDG_CONFIG_HOME` がないときは `~/.config/benitoiteh/config.toml` である。macOS でも同じ場所を使う。最小の例を示す。

```toml
default_provider = "anthropic"

[providers.anthropic]
kind = "anthropic-messages"
model = "claude-opus-5-5"
api_key = { env = "ANTHROPIC_API_KEY" }

[benitoite]
path = "/path/to/benitoite"
```

アダプタ（adapter）の種類は `anthropic-messages`、`openai-chat`、`openai-responses` の三つである。ChatGPT の購読では、`kind = "openai-responses"` と `auth = "chatgpt"` を設定し、`benitoiteh login chatgpt` を実行する。設定のキーと既定値の全体は [CLI と設定ファイル](docs/ja/design/05-interface/05-01-cli.md) にある。

## 最初の起動

最初に `benitoiteh doctor` を実行する。これは処理系、OS のサンドボックス（OS sandbox）、提供者（provider）の設定を確かめる。その後に、次のどれかを使う。

- 対話の画面には `benitoiteh` を使う。
- 非対話（non-interactive）の依頼（request）一つには `benitoiteh exec "<request>"` を使う。
- 標準入出力の上の ACP（JSON-RPC 2.0）には `benitoiteh acp` を使う。

コマンドラインの全体、終了状態、`exec` の出力は、[CLI と設定ファイル](docs/ja/design/05-interface/05-01-cli.md) を参照。

## モード

既定のモードは制限モード（restricted mode）である。制限モード（restricted mode）は、スクリプトを実行する前に承認を求め、処理系を OS のサンドボックス（OS sandbox）の中に閉じ込める。通常モード（normal mode）の既定は、`workspace-write` のサンドボックス、`on-request` の承認の方針（approval policy）、ネットワークを使わないことである。OS のサンドボックス（OS sandbox）なしでコマンドを動かすには `--sandbox danger-full-access` を使う（読み取り、書き込み、ネットワーク、プログラムに制限がない）。サンドボックスを掛けられないときに通常モード（normal mode）をサンドボックスなしで動かすには `--no-sandbox` を使う。モードはセッション（session）の間、変えられない。[モード](docs/ja/design/01-agent/01-02-modes.md)と[承認](docs/ja/design/03-safety/03-03-approval.md)を参照。

## セキュリティの範囲

セキュリティについての記述は、[セキュリティモデル](docs/ja/design/03-safety/03-01-security-model.md)を正とする。エージェントが利用者の意図どおりに動くことは保証しない。承認とサンドボックスは、行われる操作を制約するだけである。`Process.Run` を承認することは、サンドボックスが許すすべての操作を許すことと同じである。Linux では、守る場所（protected paths）が macOS より狭い。一連の処理（run）の途中で作られた入れ子のリポジトリは守られない。サンドボックスの外で動くコマンド（`danger-full-access`、`--no-sandbox`、承認を受けた `escalate`）は、利用者の権限で動く。macOS では、`sysctl` を通じて `benitoiteh` のプロセスから提供者（provider）のキーを読める。

## ライセンス

[Apache License, Version 2.0](LICENSE-APACHE) または [MIT License](LICENSE-MIT) のいずれかのもとで、利用者の選択により利用できる（`MIT OR Apache-2.0`）。

Copyright (c) 2026 tecogonaz and BenitoiteHarness contributors
