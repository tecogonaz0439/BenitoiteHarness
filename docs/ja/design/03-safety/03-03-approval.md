# 利用者の確認

> この文書は、[英語版](../../../design/03-safety/03-03-approval.md)（`docs/design/03-safety/03-03-approval.md`）の日本語の訳である。訳の元: 英語版 `docs/design/03-safety/03-03-approval.md`（blob `9419264dd07756d9e3ebeff68f476c36823a0b39`）。英語版を正とし、食い違うときは英語版に従う。

- 状態: 確定
- 未決事項: なし

## 目的と範囲

本章は、`benitoiteh` が道具（tool）の実行の前に利用者から受ける確認を定める。対象は、制限モード（restricted mode）の実行の前の確認（pre-run confirmation）、一時的なスクリプト（scratch script）の確認なしの範囲（auto-run effects）、通常モード（normal mode）の承認の方針（approval policy）、そのほかの確認（プロジェクトの作成、ウェブの取得）、非対話（non-interactive）での扱いである。確認の画面（confirmation screen）の見た目は[対話の画面](../05-interface/05-02-tui.md)で、ACP の `session/request_permission` を通した確認の受け渡しは[ACP（エディタとの連携）](../05-interface/05-03-acp.md)で定める。

## 前提

- Benitoite の事前検討（pre-study）は、エージェントハーネス（agent harness）が、同梱の Agent Skill の実行の前の確認（pre-run confirmation）と同じ内容を自らの画面で受け、LLM の道具（tool）に承認の操作を含めないと定めた（ADR 0345 の決定 1）。同じ ADR の決定 2（サーバモードの承認の画面との関係）は、試作にサーバモードがないので当てはまらない。
- 同梱の Agent Skill は、エフェクトごとに利用者に示す言葉の表を持つ（Skill の「Before running」）。
- Codex CLI の承認の方針（approval policy）は `untrusted`・`on-request`（既定）・`granular`・`never` である（[先行事例](../08-appendix/08-01-prior-art.md)）。

## 仕様

### 確認の共通の規則

【決定】確認は `benitoiteh` の画面（または `benitoiteh acp` が接続した ACP のクライアント（ACP client）の確認の画面（confirmation screen））で受け、LLM の道具（tool）には確認を承認する操作を含めない。確認の結果は、道具（tool）の結果として LLM に伝える（ADR 0345 の決定 1 を引き継ぐ）。

【決定】すべての入口に共通する規則は次のとおりである。

- 確認に示す操作の事実（スクリプトのパス、エフェクト、コマンドの全文、書く場所、ネットワークの可否、`.agents` への書き込み、読まないファイルの取り込みの件数）は、いつも `benitoiteh` が組み立て、LLM の文、道具（tool）の結果、子プロセスの出力からは確認の答えを作らない。
- 確認の画面（confirmation screen）に示す文字列（パス、コマンド、LLM の説明の文）は、端末の制御の文字と文字の向きを変える文字を目に見える形に変えてから示す（[対話の画面](../05-interface/05-02-tui.md)の「出力の示し方」）。理由: 信頼しない文字列の中の制御の文字で、本物の確認の画面（confirmation screen）に見える表示を作らせないためである。事実の中の長い空白の連なり（例: 8 文字以上）も、目に見える印（`␠×3000` の形）にまとめて示す。
- 利用者の答えは「許可する」「拒否する」「拒否して LLM に伝える文を書く（対話の画面のみ）」を基本とし、確認の種類によって「このセッションでは同じものを許可する」を加える。その一回だけに効く確認（`escalate`、`.agents` への書き込み、`read` の開かないファイルを取り込む実行、`create_project`、範囲外や守る場所（protected paths）への書く道具（tool））は、セッションの許可として記憶しない。
- 確認と答えはセッションの記録に書く。

【決定】対話の画面（`benitoiteh` の TUI）では、さらに次の規則を守る。

- 確認の画面（confirmation screen）には、LLM が書いた説明の文（`justification` など）を示してよいが、`benitoiteh` が作った事実と区別して示す。理由: LLM の説明はプロンプトインジェクションで偽られうる。答えのキーの行のすぐ上には、いつも `benitoiteh` が作った事実を置き、LLM の説明は事実より前に、行の数を限って（10 行まで）、事実と違う字下げの記号と薄い色で示す。理由: 長い説明の末尾に偽のコマンドを書いて本当の事実を画面の外へ押し出し、答えのキーの上に偽の事実が見える形を作らせない（2026-10-17 の点検で見つけた）。
- 確認の画面（confirmation screen）の題、すべての事実、答えのキーが端末の画面に収まらないときは、許す答え（`y`・`a`・`s`）を受け付けず、断る答え（`n`・`m`、ESC、Ctrl+C）だけを受け付ける。そのとき、枠のすぐ上に、収まらない事実の行の数と文字の数、端末を大きくするよう求める文を `benitoiteh` が示す。収まるかの判定は、空白をまとめる前の全文で行う。長い空白のコマンドは、収まらないものとして許す答えを受け付けない（安全側）。理由: コマンドの全文は `benitoiteh` が示す事実だが、中身は LLM が決める。長い空白や多くの行で、コマンドの先頭（危険な部分）を画面の外へ押し出し、画面に残る末尾だけを見せて許させない（2026-10-18 の点検で見つけた）。全文を別の画面で読む操作は、試作では作らない。
- 確認の答えは、その確認の画面（confirmation screen）を示した後に利用者が押したキーだけから作る。画面を示す前に届いていたキーの入力と貼り付けは捨てる。画面を示した直後の短い時間（300 ミリ秒）に届いたキーも捨てる（利用者が前の入力の続きで打ったキーで答えないため）。理由: 前の操作のために押したキーや、貼り付けた文の中の `y` が、新しい確認の答えとして使われることを防ぐ。
- 対話の画面の起動で標準入力と標準出力が端末でないときは、起動しない。非対話（non-interactive）の実行（`benitoiteh exec`）では、対話の確認ができないので、非対話（non-interactive）の扱い（後述）に従う。

【方針】ACP の起動（`benitoiteh acp`）では、確認の表示と選択の操作を ACP のクライアント（ACP client。T3Code など）の `session/request_permission` に委ねる（[ACP（エディタとの連携）](../05-interface/05-03-acp.md)の「実行の前の確認（`session/request_permission`）」）。クライアントの確認の画面（confirmation screen）では `justification` と事実の描画位置を `benitoiteh` から強制できないため、`justification` は確認の画面（confirmation screen）の表示に含めず、`benitoiteh` が組み立てた事実の全文だけを、クライアントが省略せずに表示する欄へ載せる。また、人間による毎回の確認を成り立たせるため、クライアント側で自動承認を行わない設定（T3Code の Supervised 相当）で使うことを前提条件とする。

### 制限モードの確認

【決定】`benitoite_run` と `benitoite_test` は、次のときに確認を受ける。

- そのスクリプト（テストでは指定したファイルとディレクトリの組）について、セッションに記憶した確認済みの範囲と上限がまだないとき（セッションで初めて実行するとき、または前に ACP の一回限りの許可 `allow_once` だけで実行したとき）。
- `main`（テストでは、選んだテストの関数の和）の宣言したエフェクトの名前・範囲、または実行の上限が、そのスクリプトについてセッションに記憶したものより広がったとき。エフェクトは、確認の直前に得た処理系の検査の報告から取る（[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「実行の前の検査の報告」）。`Log` は独立した原子の名前として表示し、増えたかの判定に数える。`Assert.Check` は、増えたかの判定に数えず、確認の画面（confirmation screen）にも示さない（同節）。
- 【決定】そのスクリプトが、`read` の開かないファイルを取り込むとき（毎回。一時的なスクリプト（scratch script）も含む）。確認の画面（confirmation screen）には、取り込む読まないファイルの数を示す（同節）。

宣言したエフェクトが、セッションに記憶した確認済みの範囲に収まるときは（`.agents` への書き込みと `read` の開かないファイルの取り込みがない限り）、スクリプトの中身が変わっていても確認しない。これは ADR 0345 の決定 1 のとおりである。理由: 検査を通ったスクリプトは、エフェクトにない組み込みの操作を行わず、OS のサンドボックス（OS sandbox）もエフェクトに応じて範囲を狭める（[OS のサンドボックス](03-02-sandbox.md)の「制限モードの方針」）。中身の変化ごとに確認すると、確認の回数が増えて確認を読まずに許可するようになる。対話の画面（TUI）の `[y]` は、その対象について確認したエフェクトの範囲をセッションに記憶することを兼ねる。ACP（`benitoiteh acp`）では、「今回だけ実行を許しセッションに記憶しない（`allow_once`）」と「このセッションの間、その対象に確認したエフェクトを記憶する（`allow_always`）」を選べる。`allow_once` は、既存のセッションの記憶を消すのでも広げるのでもなく、その一回の呼び出しの実行（承認直後の再検査を含む）にだけ効く（[ACP（エディタとの連携）](../05-interface/05-03-acp.md)の「確認の種類ごとの選択肢と記憶の範囲の対応表」）。

【決定】セッションの記憶は、エフェクトの名前ごとの範囲の原子と、実行の上限の欄ごとの最大値とする。承認したときの未読の取り込みの件数は記憶に入れず、確認の単位（実行する対象の実のパスと入口の形、又はテストの対象の組）ごとの印として持つ。確認の単位（鍵）には、対象の実のパスと入口の形（単一ファイルかプロジェクトか）を含める。一回限りの許可の集合にも入口の形を入れ、実行の直前まで運ぶ。範囲は同じ名前の一つの原子で覆うかで判定し、上限は欄ごとの `bytes`（`wasmFuel` は `value`）で比べる。記憶に値が無い欄は処理系の既定を基準にし、既定の値は上がったとせず、既定でない値と不明は上がったとする。記憶に値がある欄は、今回の値が記憶より大きければ上がったとする。確認の後に再検査をしても、今回の原子が記憶した原子に覆われ、どの上限も記憶より上がっておらず、未読の取り込みの件数が確認したときの印より増えていなければ実行する。広がった・上がったときは実行せず、`The script changed after the effects were confirmed` で始まる文を返す。未読の取り込みの件数が増えたときも実行せず、`The script or one of its imports changed after the approval` で始まる文を返す。尋ねられない経路（exec、ACP の `--approval never`）では、承認の後に未読が増えたときも、`<path> import files that benitoiteh does not read; run them interactively to confirm.` を返す。承認の後に入口か取り込みが変わって、読んでいないファイル（内容が報告と違うものを含む）が増えたときも、実行せずに止める。処理系の E0512 は `--allow-effects` を超えるエフェクトだけを断り、同じ範囲の中の入口の変化は断らない。上限を読めない報告は、確認の後でも実行せず、上限を読めなかったことを述べる別の文を返す。未読の取り込みの件数を印に残すのは、確認の画面（confirmation screen）に出した件数と、実行の直前の再検査の件数を照らすためである（TUI の `[y]`、ACP の `allow_once`・`allow_always`、非対話（non-interactive）の `--allow` のどれでも同じ）。`allow_always` の記憶は件数を持たないので、記憶で通る後の呼び出しは、未読の取り込みがあれば今までどおり確認を受ける。理由: 名前だけを記憶すると、`package.bnt` の上限を上げる変更や、同じ名前のまま書き込み先を広げる変更が確認を経ずに通る。入口の形を鍵に含めるのは、同じ `main.bnt` でも、ファイルの入口（隣の `package.bnt` を読まず、依存を使えない）とプロジェクトの入口（`package.bnt` の上限と依存を使う）では確認の意味が違うためである。

【決定】記憶に原子を足すと千個を超えるときは、全対象へ畳まずに原子を足さない。そのときは、確認した原子と上限をその呼び出しの一回限りの集合として再検査に渡し、その一回だけ実行する。次の呼び出しでは確認し直す。理由: 記憶を全対象へ畳むと、利用者が一度も見ていない範囲を許したことになる。

【決定】確認の画面（confirmation screen）には次のものを示す。

- スクリプトのパスと、入口の形（`single file` か `project`）と、前に確認したエフェクトがあれば、増えたエフェクト。テストの確認には入口の形を示さない。理由: テストの報告は Target ごとに入口の形を持ち、ファイルとディレクトリを混ぜた対象を一つの報告として返すためである。
- 範囲を取るエフェクト（`File.Read`・`File.Write`・`Http.Connect`）の原子を、名前の行の下に字下げして一行ずつ示す。記憶に覆われない原子に `+` を付ける。
- 実行の上限のうち、出どころ（`source`）が既定でない欄と、既定でも記憶より上がった欄を、既定の値と並べて示す（例: `wasm-memory 4GiB (package.bnt; default 64MiB)`、`+ wasm-memory 64MiB (default)`）。記憶より上がった欄に `+` を付ける。欄が報告に無いまま上がったときは、その欄が報告に無いことを示す。`limits` が `null` の報告では、処理系が上限を報告しなかったことを示す。テストでは同じ（欄、値、出どころ）の組を一度だけ示し、その組を持つ対象の件数を添える。対象のパスは Targets の行に示す。理由: 上限だけが確認し直す理由のときも、画面から分かるようにするためである。
- エフェクトごとに、同梱の Skill の表の言葉（「writes to standard output and standard error」など）を示す。試作は英語だけで示す（2026-10-17 に設計者が決めた）。言葉を多言語化する案は、[未実装の案](../proposals.md#確認の画面の言葉を多言語化すること)に置く。
- OS のサンドボックス（OS sandbox）が許す範囲（書ける場所（writable roots）、ネットワーク）。ネットワークは三つの値（通信なし・中継・IP のすべて）で示す。中継のときは、確認した範囲の名指しの宛先、`restricted.allowed_domains`、名指しでない IP アドレスと私的なアドレスに解ける名前の断り、`Process.Run` で起動したプログラムも同じ中継を使うこと、評価の例外の口があればそのポートを示す。`Http.Listen` を含むときは IP のすべてを許すことと、`Http.Connect` も含むときはその宛先が限られないことを示す（[OS のサンドボックス](03-02-sandbox.md)の「通信の中継」）。
- 通信の中継（network relay）の実行の途中の確認では、鍵の行を `[y] allow for this run  [s] allow this domain for this session  [n] decline` とし、ACP の一度だけ許す選択肢の名前を `Allow for this run` とする。通常モード（normal mode）の `bash` の確認の鍵の行と選択肢の名前は変えない（後述の「通信の確認」）。
- `Process.Run` を含むときは、`benitoiteh` が許すプログラムの一覧（処理系と、利用者の設定で許したもの）と、一覧にないプログラムの起動は OS のサンドボックス（OS sandbox）が拒否することを示す。理由: 制限モード（restricted mode）では、スクリプトが起動しようとするコマンドの多くが拒否される。実行して失敗してから知るより、確認の時点で知る方がよい。あわせて、`Process.Run` を許すと、処理系で別のスクリプトを起動して、ほかのエフェクトもサンドボックスの範囲で使えるようになることを示す（[セキュリティモデル](03-01-security-model.md)の「保証しないこと」）。macOS で、処理系のほかのプログラムを許しているときは、そのプログラムがプロセスグループを抜けて起動したプロセスを、道具（tool）の終わりに止められないことも示す（[OS のサンドボックス](03-02-sandbox.md)の「子プロセスの後始末」）。
- 報告が、スクリプトが標準のシェルの関数（`Process.shell`）を参照していると示し（`processShellReference` が `"present"`）、エフェクトに `Process.Run` を含むときは、そのことと、制限モード（restricted mode）ではシェルの起動を OS のサンドボックス（OS sandbox）が拒むこと。参照がないという報告を、シェルが起動されないことの証明として示さない（[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「実行の前の検査の報告」）。

### 一時的なスクリプト

【決定】`benitoite_scratch` は、エフェクトが確認なしの範囲（auto-run effects）に収まれば、確認なしで実行する。範囲の既定は、エフェクトなし、`Console.Write`、`Log`、`State`、`Process.Exit` とする。範囲を超えれば、`benitoite_run` と同じく確認を受ける。

- ADR 0345 の決定 3 の既定（エフェクトなしと `Console.Write`）に `State` を加えた。理由: `State` は可変のセルとタスクの操作を表し、プログラムの外に作用しない（Benitoite の設計書 01-07「Built-in effects」）。下調べの計算でよく使い、確認を求める理由がない。
- 【決定】`Process.Exit` も既定に加えた（2026-10-17 に設計者が承認した）。理由: `Process.Exit` は、スクリプトの実行を、選んだ終了状態で終えるだけであり、プログラムの外に作用しない。`benitoiteh` は、子プロセスの終了状態を道具（tool）の結果として示すだけで、確認とサンドボックスの判定に使わない（[OS のサンドボックス](03-02-sandbox.md)の「サンドボックスの掛け方」）。終了状態を偽られても、確認とサンドボックスは変わらない。`v0.0.6` 以降の Skill（`v0.0.7` を含む）は、入口の関数で失敗したら終える `try e or die` を勧め、`or die` は `Process.Exit` を加える。既定に加えなければ、Skill のとおりに書いた一時的なスクリプト（scratch script）が、毎回確認を受ける。同じ Skill の「Before running」も、確認を求めるエフェクトに `Process.Exit` を挙げていない。
- 利用者の設定 `restricted.scratch_auto_effects` で、範囲に `File.Read`・`Clock.Time`・`Random.Generate`・`Process.Environment` を加えられる。既定に含む `Console.Write`・`State`・`Process.Exit`・`Log` も書けるが、許可は広がらない。範囲は既定と設定の集合の和とし、重なっても許可は変わらない。`File.Write`・`Process.Run`・`Console.Read`・`Http.Connect`・`Http.Listen` は加えられない。プロジェクトの設定では範囲を変えられない（ADR 0345 の決定 3）。理由: 加えられないものは、プログラムの外の状態を変えるか、制限モード（restricted mode）の起動の規則に関わるか、外部と通信する操作である。
- 【決定】`Log` も確認なしの既定に加える（2026-10-27 に設計者が決めた）。理由: 未処理の `Log` の既定の出力先は標準エラー出力だけである。ファイルなどに出す受け手の `File.Write` などは別のエフェクトとして残り、その確認と OS の制限を別に掛ける（[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「実行の前の検査の報告」）。`benitoite_run` と `benitoite_test` はこの確認なしの範囲（auto-run effects）を引き継がず、対話ではその対象について確認した範囲、非対話（non-interactive）では `--allow` の範囲だけを許す。
- 確認なしで実行するときは、OS のサンドボックス（OS sandbox）で読める範囲を、プロジェクトのディレクトリ（project directory）、一時ディレクトリ（session temp directory）、処理系の実行ファイル、処理系の動作に要る OS の場所（システムのライブラリなど）に限る。書ける場所（writable roots）は一時ディレクトリ（session temp directory）だけとする。理由: ADR 0345 の決定 3 は、`File.Read` を範囲に加えるときは読める場所を限ることを勧めている。確認なしで動くスクリプトに、ファイルシステムのほぼ全体を読ませないためである。Linux では、この範囲を Landlock の読み取りの権利で限る。2026-10-17 に、読める範囲を限る Landlock の規則が働くことを確かめた。【決定】macOS では、処理系の動作に要る OS の場所に、`/` そのもの、読める場所（プロジェクト、一時ディレクトリ（session temp directory）、処理系）の上位の各ディレクトリのメタデータ（そのディレクトリの中の一覧は含まない）、時間帯の情報（`/private/etc/localtime` と `/private/var/db/timezone`）を含める。理由: 2026-10-18 に `v0.0.7` で、`/` か上位のディレクトリのメタデータを読めないと処理系が異常終了か内部の誤りで終わり、時間帯の情報を読めないと `Clock.localOffsetMinutes()` が 0 を返すことを確かめた。`Clock.Time` は利用者が範囲に加えられるので、確認の有無で値が変わるのを避ける。確認を経て実行するときは、`benitoite_run` と同じ方針とし、読める範囲を限らない。理由: 利用者が読まないファイルの取り込みを許した実行は、実行のときにそのソースを読み直すので、狭い範囲では失敗する。
- 【決定】確認なしの経路は、上限が不明な報告と、既定と違う上限の報告には使わない。確認に回す。`v0.0.15` の単一ファイルの入口では既定の値だけなので今は届かないが、規則として揃える。理由: 確認なしで実行する判断はエフェクトの名前だけで行うが、上限が変わると利用者が確認した実行の条件が変わる。処理系に単一ファイルの入口の上限を変える手段が加わったときにも、確認を飛ばさないようにするためである。
- 【決定】`benitoite_scratch` は処理系に単一ファイルの入口として渡す。コードに `dependency` を書くと、処理系の検査が E0932 で断り、確認を求めず実行もしない（診断を道具（tool）の結果として返す）。取り込めるのは、一時ディレクトリ（session temp directory）の下のモジュールと標準ライブラリだけである。その中に `read` の開かないもの（読まないファイルの規則に当たるもの）があれば、前節のとおり毎回確認を求める。理由: 処理系（`v0.0.15`）は、ファイルを渡したときの単一ファイルの入口で `dependency` を受け付けない（[CLI](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/design/06-tooling/06-01-cli.md)の「Specifying directories (first release)」）。

### 通常モードの承認の方針

【決定】通常モード（normal mode）の承認の方針（approval policy）は、次の三つから選ぶ。既定は `on-request` とする。

| 方針 | `bash` | `write`・`edit` | `escalate` の要求 |
|---|---|---|---|
| `untrusted` | 毎回確認する | 書ける場所（writable roots）の中は確認しない。外は確認する | 確認する |
| `on-request` | サンドボックスの中で確認なしに動かす | 書ける場所（writable roots）の中は確認しない。外は確認する | 確認する |
| `never` | サンドボックスの中で確認なしに動かす | 書ける場所（writable roots）の中は確認しない。外は拒否する | 拒否する |

- `untrusted` の `bash` の確認では、「このセッションでは同じコマンドを許可する」を選べる。同じかは、コマンドの文字列の完全な一致で判定する。Codex CLI のコマンドの規則（Starlark で書く前方一致の規則）は試作では作らない。理由: 規則の言語を持つと実行ファイルと設計が大きくなる。完全な一致なら、許可がほかのコマンドに広がらない。
- 【決定】`escalate` の承認は、その一回だけに効く。「このセッションでは同じコマンドを許可する」を選べない。理由: 文字列が同じでも、コマンドが読むスクリプト（`./build.sh` など）を LLM が `write`・`edit` で書き換えれば、動く内容は変わる。サンドボックスの中のコマンドなら、内容が変わっても OS のサンドボックス（OS sandbox）の範囲にとどまるが、サンドボックスの外で動かすコマンドには、その上限がない。
- 書ける場所（writable roots）の外と、書ける場所（writable roots）の中の守る場所（protected paths。`.git` と `.benitoiteh`）への `write`・`edit` は、`danger-full-access` の方針のときは確認しない（`.agents` の下を除く）。どの方針でも、書ける場所（writable roots）は、選んだサンドボックスの方針（sandbox policy）のもの（`read-only` は一時ディレクトリ（session temp directory）だけ、`workspace-write` はプロジェクトと一時ディレクトリ（session temp directory）と設定で足した場所）とする（[道具](../01-agent/01-03-tools.md)の「書く道具のパスの規則」）。
- サンドボックスを掛けられずに `--no-sandbox` で動かすときも、表は選んだサンドボックスの方針（sandbox policy）のまま使う（書き込みの確認は省かない）。サンドボックスを掛けていないときの `escalate` の要求は、外に出る意味がないので、`escalate` でない `bash` の呼び出しと同じに扱う。
- `never` は `exec` の承認の方針（approval policy）でもある（後述）。

### そのほかの確認

| 道具（tool） | 確認するとき | 示すもの |
|---|---|---|
| `create_project` | 毎回 | 作るディレクトリの絶対パス |
| `web_fetch` | 利用者の設定の一覧にないドメインを、セッションで初めて取得するとき | URL の全体とドメイン |
| `benitoite_package_update` | `package.bnt` が変わるとき、毎回 | 依存の別名、パッケージの名前、ハッシュの前後、エフェクトの `+`/`-` の差、部品の行。前の記録が無いときは、その事実と今の集合。依存の `path` は示さない |

【決定】`benitoite_package_update` の確認は覚えない。対話の画面（TUI）の `[y]` は一回だけ書き、ACP（`benitoiteh acp`）では `allow_once` と `reject_once` だけを出す（[対話の画面](../05-interface/05-02-tui.md)、[ACP（エディタとの連携）](../05-interface/05-03-acp.md)の「確認の種類ごとの選択肢と記憶の範囲の対応表」）。理由: 確認のたびに、そのときの依存の差を見せるためである。変化がないとき（`unchanged`・対象なし）は確認しない。

【決定】`web_fetch` の確認の答えは、「今回だけ取得する」「このセッションの間、このドメインを許す」「拒否する」の三つとし、対話の画面では「拒否して LLM に伝える文を書く」`[m]` も出す。利用者の設定の一覧には加えない（2026-10-17 に設計者が決めた。ADR 0347 の残る点）。ドメインを恒久に許すときは、利用者が設定のファイルの一覧に書く。理由: `benitoiteh` が利用者の設定のファイルを書き換えずに済み、確認の画面（confirmation screen）での一度の操作で恒久の許可が増えることを避ける。

### 通信の確認

【決定】通常モード（normal mode）の `[normal] network = "proxy"` の中継の方式で、許していないドメインへの通信は、コマンドの実行の途中で確認する（[OS のサンドボックス](03-02-sandbox.md)の「通信の中継」）。確認の画面（confirmation screen）には、ドメインとポート、コマンド、作業ディレクトリを示す。許可はドメインのすべてのポートに効くので、要約にそのことを書く（`Allowing it covers every port of <ドメイン>.`）。答えは `[y]` このコマンドだけ許す、`[s]` このセッションの間このドメインを許す、`[n]` 断る、とする。承認の方針（approval policy）が `never` のときと、`exec` では尋ねずに断る。

【決定】制限モード（restricted mode）で `Http.Connect` だけを確認した実行でも、中継が名指しの範囲に覆われない名前を尋ねるときは、同じ確認の台帳を通す。確認の画面（confirmation screen）には、ドメインとポート、実行している道具（tool）とスクリプトの表示のパス（`benitoite_run main.bnt`、`benitoite_test tests/a.bnt, tests/b.bnt`、`benitoite_scratch scratch-1.bnt` の形）、プロジェクトの実のパスを示す。要約は `Allow the script to connect to <host>:<port>? Allowing it covers every port of <host>.` とする。答えは `[y] allow for this run`（この実行の間だけ許す）、`[s]` このセッションの間このドメインを許す、`[n]` 断る、とし、ACP の一度だけ許す選択肢の名前は `Allow for this run` とする。`optionId` は通常モード（normal mode）と同じ `allow-once` のままとし、ACP の選択肢の並びと意味を変えない。通常モード（normal mode）の `bash` の確認の答えの名前（`[y] allow for this command` と `Allow for this command`）は変えない。

許可は、通常モード（normal mode）ではそのコマンドの間、制限モード（restricted mode）ではその実行の間だけ効く。実行が終わったら、答えを待っていた接続も断り、後から届いた答えはどの許可にも加えない（[OS のサンドボックス](03-02-sandbox.md)の「通信の中継」）。

### .agents への書き込み

【決定】`.agents` の下に書く操作（[道具](../01-agent/01-03-tools.md)の「書く道具のパスの規則」の `write`・`edit`、`write_agents` を付けた `benitoite_run`・`benitoite_test`・`benitoite_scratch`）は、一回ごとに利用者の確認を受ける。`danger-full-access` でも、`write`・`edit` が `.agents` の下に書くときは一回ごとに確認する（非対話（non-interactive）の `exec` では `--allow-agents-write` が無ければ拒む）。`bash` はこのモードでは確認しない。

- 確認の要求に `.agents` への書き込みであることを事実（`agents_write`）として載せ、画面には `This call may write agent skills and settings under .agents/. This approval covers this call only.` を別の行で示す。エフェクトの確認の要約には `, and let it write .agents/ (agent skills and settings) this time` を足す。
- この確認は覚えない。同じスクリプトの同じエフェクトを前に確認していても、`write_agents` を付けた実行は毎回確認する。対話の画面（TUI）では、`[y]` がエフェクトのセッション記憶を兼ねるため、エフェクトの確認そのものは今までどおり覚え、`.agents` への書き込みの許可だけを覚えない。ACP（`benitoiteh acp`）では、`write_agents` を付けた実行（および `read` の開かないファイルを取り込む実行）には一回限りの選択肢（`allow_once` と `reject_once`）だけを出し、エフェクトの集合もその呼び出し限りとしてセッションには記憶しない（[ACP（エディタとの連携）](../05-interface/05-03-acp.md)の「確認の種類ごとの選択肢と記憶の範囲の対応表」）。
- 制限モード（restricted mode）では、書く道具（tool）の確認は `.agents` の `.bnt` に書くときだけ求める。
- 非対話（non-interactive。`benitoiteh exec`、および `--allow-agents-write` を付けた `benitoiteh acp`）では、`--allow-agents-write` を付けたときだけ、`.agents` への書き込みを確認なしに許す。エフェクトの確認は、続けて `--allow` の範囲（`acp` で範囲を超えるときは承認の方針（approval policy））でも確かめる。`exec` で付けないときは、`Writing under .agents/ (agent skills and settings) needs confirmation, and this non-interactive run does not allow it. Rerun exec with --allow-agents-write, or stop and report.` を道具（tool）の結果として返す。`--allow-agents-write` は対話の画面（`tui`）の形では使い方の誤りとする。

理由: [OS のサンドボックス](03-02-sandbox.md)の「.agents の守り」。覚えないのは、一度確認したスクリプトが、その後に利用者の知らないうちに `.agents` を書き換え続けることを防ぐためである。

### 非対話での扱い

【決定】尋ねない起動（non-asking run。`benitoiteh exec`、および `benitoiteh acp` の `--approval never`）では、対話の確認ができないので、次のように扱う。ADR 0345 の決定 4 を元にする。

- 制限モード（restricted mode）では、許可するエフェクトを `--allow` で指定する（例: `--allow File.Read,File.Write`）。名前は、処理系の `--allow-effects` と同じ 14 個の原子の名前（`Log` を含み、`IO.All`・`Fail` は受け付けない）とする。`benitoite_run` と `benitoite_test` は、エフェクトが `--allow` の範囲に収まるときだけ実行する。一時スクリプトの確認なしの範囲（auto-run effects）は引き継がない。テストの `Assert.Check` は、いつも収まるものとして扱う。`--allow` を省いたときは、空の集合として扱う。一時スクリプトは次の専用の規則に従う。
- 【決定】`--allow` の `Http.Connect` は名前だけの許可であり、実行の途中の確認で作る名指しの範囲を作らない。中継が通す名前と `Http.Listen` の扱い、評価の例外の口は、[OS のサンドボックス](03-02-sandbox.md)の「通信の中継」に従う。
- 【決定】`--allow` の判定は名前だけで行い、範囲は問わない。記憶には、その名前の全対象を入れる。上限は記憶に入れない。この枝で許した呼び出しには、事実の名前ごとの全対象と、事実の上限の値を一回限りの集合として再検査に渡す。記憶に上限が無いので、既定と違う上限があるときは次の呼び出しでも「上がった」となり、もう一度この枝を通る。既定のままの上限は上がったとせず、記憶した範囲で実行する。ACP でも同じ枝を使い、対話の確認と `--allow` が混じった後に上限が上がっても、この枝で実行できる。理由: `--allow` は処理系の `--allow-effects` と同じく名前だけの許可であり、範囲付きの事前許可を足すと、利用者が見ていない範囲を許すことになる。上限を記憶すると、次の呼び出しで上がりを確かめなくなる。
- 【決定】既定と違う上限があるときは、承認の経路とモードによらず、実行の結果の本文に `Limits: wasm-memory 4GiB (package.bnt; default 64MiB)` の形の一行を足す。テストでは同じ組を一度だけ示し、その組を持つ対象の件数と、道具（tool）が解決した対象のパスを `; targets: <パス,...>` の形で添える。理由: 既定と違う上限を、画面の有無によらずセッションの記録に残すためである。
- 【決定】`read` の開かないファイルを取り込むスクリプトとテストは、範囲に収まっても実行せず、`<paths> import files that benitoiteh does not read; run them interactively to confirm.` を返す（[Benitoite の処理系との連携](../04-benitoite/04-01-benitoite-integration.md)の「実行の前の検査の報告」）。
- 【決定】`benitoite_scratch` は、確認なしの範囲（auto-run effects）と `--allow` の和に収まれば実行する。このとき、`File.Read` が `--allow` になく確認なしの範囲（auto-run effects）だけで許されるなら、読める範囲を確認なしの実行と同じに限る（前述の「一時的なスクリプト」）。和は、その一回の実行だけに使い、一時的なスクリプト（scratch script）のパスについて許した範囲として残さない（`--allow` で許した分だけを残す）（2026-10-18 に設計者が承認した）。理由: 2026-10-18 に、点検で、和をパスの範囲として残すと、LLM がそのファイルを書き換えて `benitoite_run` で動かし、`--allow` にない `File.Read` を、読める範囲を限らずに使えることを確かめた。利用者が `File.Read` を確認なしの範囲（auto-run effects）に加えたのは、読める範囲を限った実行を前提にした選択である。
- 範囲を超えるスクリプトは実行せず、`This non-interactive run allows only these effects: <list>. <path> uses: <list>. Narrow the uses of main, or stop and report.` を道具（tool）の結果として LLM に返す。テスト（`benitoite_test`）では、【決定】`This non-interactive run allows only these effects: <list>. <paths> use: <list>. Narrow the uses of the tests, or stop and report.` を返す（`<paths>` は指定した対象の表示用のパスを `, ` で繋いだもの）。理由: テストのエフェクトは `main` でなく選んだテストの関数の宣言の和なので、`main` を狭めるよう求める文では LLM が直す箇所を誤る。同じ一連の処理（run）で 3 回続いたら、処理を止めて、終了状態で失敗を示す。
- 通常モード（normal mode）では、承認の方針（approval policy）を `never` とする。起動のときに `--sandbox danger-full-access` を指定すれば、サンドボックスなしで動かす。
- `web_fetch` は利用者の設定の一覧のドメインだけを取得し、`create_project` は `--project-parent` の下にだけ作る。
- `benitoite_package_update` は、引数の検査の後、`package.bnt` の種類も存在も調べず、処理系も起動せずに断る。断りの文は、`package.bnt` の依存の記録の更新には対話の確認が要ることを示し、止めて報告するよう求める。ACP の `--approval never` も同じにする。理由: 下見が macOS で本物の `package.bnt` を一時的に書き換えるので、確認できない実行では起動しないこと自体に意味がある。

ADR 0345 の決定 4 は、範囲を超えるスクリプトを実行せずに「理由を示して終わる」とした。試作では、すぐには終わらず、まず LLM に理由を返す。理由: LLM は `main` の `uses` を必要な範囲に狭めて書き直せることが多い（同梱の Skill も `IO.All` ではなく細かいエフェクトを書くよう求めている）。書き直せば依頼（request）を果たせる場面で、すぐ終わると評価の成功率が下がる。範囲を超える実行が起きないことは変わらない。この変更は Benitoite の事前検討（pre-study）に戻さず、`benitoiteh` の決定とする（2026-12-05 に設計者が決めた）。理由: `benitoiteh` の確認と非対話（non-interactive）の振る舞いは、本設計書で定める。
