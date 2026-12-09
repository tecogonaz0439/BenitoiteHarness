---
name: archive-and-bundle
description: BenitoiteHarness のソースの tar.gz・zip と、ブランチとタグの git bundle を作るときに使う。ブランチを保存して整理するときと、bundle から戻すときにも使う。
---

# ソースのアーカイブとブランチの bundle

ソースのアーカイブと、ブランチ・タグの控え（git bundle）を作る手順である。公開対象外の資料はこのリポジトリの外で管理するので、この道具では扱わない。出力はすべて `work/`（git の追跡外）に置く。道具は同じディレクトリの `archive.sh` で、既にある出力のファイルは上書きせず、リモートには何も送らない。`archive` は `.partial` の名前で作り、照合が通ってから正式な名前へ移す。`.partial` も上書きせず、失敗したら今回作った `.partial` を消して止まる。リポジトリ内で呼び出す。macOS の bash 3.2 で動き、git、tar、zip、unzip を使う。

## ソースのアーカイブ

`.claude/skills/archive-and-bundle/archive.sh archive [<コミット>]`（既定は `HEAD`）で、tar.gz と zip を両方作る。

- ファイル名は `BenitoiteHarness-<タグ>-<ブランチ>-<短いコミット>.<拡張子>` とする（例: `BenitoiteHarness-v0.0.1-gamou-12345678.tar.gz`）。2026-10-21 に設計者が、処理系の命名規則に準じることを決めた。短いコミットは 8 文字に固定する。
- タグは、コミットに付いたタグを使う。付いていなければ直近のタグを使う。タグがなければタグの部分を省き、`BenitoiteHarness-gamou-<短いコミット>.{tar.gz,zip}` とする。
- ファイル名のブランチは、指定したコミットを `gamou` が含むなら `gamou`、次に現在のブランチ、それも含まなければコミットを含む手元のブランチの最初のものとする。ブランチ名とタグ名の `/` はファイル名では `-` に替える。
- 中の最上位のディレクトリは、タグの付いたコミットなら `BenitoiteHarness-<版>/`（タグの `v` を除く。例: `BenitoiteHarness-0.0.2/`）、ほかは `BenitoiteHarness-<短いコミット>/` とする。
- 道具は、中のファイルの数がコミットの木のファイルの数と一致することを確かめる。
- アーカイブに入るのは、コミットした追跡中のファイルだけである。`reference/`、`work/`、`target/`、コミットしていない変更は入らない（追跡外であることが前提）。作る前に `git status` で、入れたい変更がコミットしてあるかを確かめる。

アーカイブを作るのは、設計者に頼まれたときである（リリースのタグを付けた後など）。作ったら、ファイル名と大きさを報告する。

## ブランチとタグの bundle

ブランチを整理するときは、消す前に bundle に保存する。消すのは設計者の指示があるときだけで、push 済みの `gamou` とリモートのタグは扱わない。

1. 消す候補を示す。`git branch -vv`、`git tag`、`git worktree list` で、ブランチとタグ、作業ディレクトリが使っているブランチを確かめ、`gamou` に取り込み済みか（`git merge-base --is-ancestor`）を添えて設計者に示す。記録の文書（`docs/plan/results/`、`tools/skill-eval/results/` など）が引くコミットを持つブランチは、そのことも示す（保存先は `work/bundles.md` に記録する）。
2. 保存する。
   - 選んだ参照: `archive.sh bundle <名前> <ブランチやタグ>...`
   - `gamou` とリリースのタグ（`v<数字>…`）以外のすべて: `archive.sh bundle <名前> --all-except-main`（旗の名前は手本との互換のため維持する）
   出力は `work/BenitoiteHarness-<名前>-<日付>.bundle`（例: `BenitoiteHarness-branches-and-tags-before-cleanup-2026-10-11.bundle`）。道具は `git bundle verify` に加えて、保存した参照ごとに bundle の中の値が手元の値と一致することを確かめ、一つでも合わなければ何も消さずに止まる。
3. 消す。設計者の指示があれば、同じ呼び出しに `--delete` を付ける（保存と確かめの後に、保存した手元のブランチとタグを消す）。`gamou`、今のブランチ、リリースのタグ（`v<数字>…`）は消さない。作業ディレクトリが使っているブランチは git が拒むので残る（必要なら作業ディレクトリを先に片付ける）。
4. 記録する。bundle のファイル名、中の参照の数、記録の文書が引くコミットとそのブランチ、戻し方を、`work/bundles.md`（git の追跡外）に残す。手元に残す控えのブランチも同じ文書に記録する。bundle とこの記録は片付けで消さない。

戻し方: `git fetch work/<bundle> 'refs/heads/<名前>:refs/heads/<名前>'`（タグは `refs/tags/<名前>:refs/tags/<名前>`）。中の参照の一覧は `git bundle list-heads work/<bundle>`。

## 注意

- `work/` のアーカイブと bundle は git の追跡外で、このリポジトリの履歴には残らない。消すと戻せないので、片付けでも消さない。
- push と、リモートのブランチやタグの削除は、このスキルでは行わない。push は設計者の指示を得てから、スキル `git-workflow` に従って行う。

## 出典

Benitoite の `.claude/skills/archive-and-bundle/SKILL.md` と `archive.sh` の作業ツリーの写しを、本リポジトリ向けに改めた。作業ツリーを手本にしたのは、2026-10-21 のオーケストレータの依頼による。コピー元のスキルの最終変更コミットは `a0d652c0f01c09da9326d9002dba442d628ed0ff`（`git -C ../Benitoite log -1 --format=%h -- .claude/skills/archive-and-bundle` は `a0d652c0`）である。コピー元の `archive.sh` はリリース `v0.0.10`（コミット `37e6ae3de29e40f26e39c55596c7739eb94759a8`）と同じであり、`SKILL.md` は `a0d652c0` で bundle の記録先を `work/bundles.md` に変えた 2 行だけが同リリースと異なる。取り込み時点で `a0d652c0` を含むリリースのタグはなく、コピー元のスキルに未コミットの変更はなかった。
