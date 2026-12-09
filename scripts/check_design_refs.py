#!/usr/bin/env python3
"""設計書への参照と、英語版・日本語版の対応を照合する。

確かめること:
1. crates/・scripts/・tools/ の参照の「」の中が、その章の英語版の見出しにあること。
2. docs/design/ と docs/ja/design/ の同じ相対パスのファイルがあり、見出しの数と水準の並びが同じであること。
3. docs/ja/design/ の各ファイルの訳の元の blob SHA-1 が、英語版の今の内容と一致すること。
4. 英語版の同じファイルの中で、見出しから作る GitHub のアンカーが重複しないこと。

処理系 Benitoite の設計書を引く参照（02-10・06-04・06-06）は、1 の対象から除く。
"""

from __future__ import annotations

from bisect import bisect_right
from dataclasses import dataclass
from pathlib import Path
import re
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]
SOURCE_ROOTS = ("crates", "scripts", "tools")
EXCLUDED_SOURCE_DIRS = {
    ("tools", "skill-eval", "tasks"),
    ("tools", "skill-eval", "results"),
}
# ハーネスの設計書ではなく、処理系 Benitoite の設計書を引く章。
BENITOITE_CHAPTERS = {"02-10", "06-04", "06-06"}

HEADING = re.compile(r"^ {0,3}(#{1,6})[ \t]+(.+?)[ \t]*$")
FENCE = re.compile(r"^ {0,3}(`{3,}|~{3,})(.*)$")
COMMENT_PREFIX = re.compile(r"^[ \t]*(//[!/]?|--|#|\*(?!/))[ \t]*")
CHAPTER_PREFIX = re.compile(r"(?<![0-9-])([0-9]{2}-[0-9]{2})(?:\s*の)?\s*(?=「)")
CONTINUATION = re.compile(r"\s*(?:(?:[、・]|および|と)\s*)*")
SAME_CHAPTER = re.compile(r"同\s*$")
BLOCK_QUOTE = re.compile(r"「([^「」]+)」")
NESTED = re.compile(r"\s*の\s*$")
BLOB = re.compile(r"blob `([0-9a-f]{40})`")
ANCHOR_STRIP = re.compile(r"[^\w\s-]", re.UNICODE)


@dataclass(frozen=True)
class BlockLine:
    joined: int
    original: int
    number: int


def design_headings(path: Path) -> list[tuple[int, str, int]]:
    """コードのブロックの外の見出しを、水準・文字列・行番号で返す。"""
    headings: list[tuple[int, str, int]] = []
    fence = ""
    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        delimiter = FENCE.fullmatch(line)
        if fence:
            if delimiter and delimiter[1].startswith(fence) and not delimiter[2].strip():
                fence = ""
            continue
        if delimiter:
            fence = delimiter[1]
            continue
        match = HEADING.fullmatch(line)
        if match:
            headings.append((len(match[1]), match[2], number))
    return headings


def design_paths(root: Path, language: str) -> dict[str, Path]:
    """言語ごとの設計書の相対パスを返す。"""
    base = root / ("docs/design" if language == "en" else "docs/ja/design")
    paths: dict[str, Path] = {}
    for path in sorted(base.rglob("*.md")):
        relative = path.relative_to(base)
        paths[relative.as_posix()] = path
    return paths


def chapter_headings(root: Path) -> dict[str, set[str]]:
    """章番号から英語版の見出しの集合を作る。"""
    headings: dict[str, set[str]] = {}
    for relative, path in design_paths(root, "en").items():
        name = Path(relative).name
        if len(name) < 5 or not re.fullmatch(r"[0-9]{2}-[0-9]{2}", name[:5]):
            continue
        headings.setdefault(name[:5], set()).update(text for _, text, _ in design_headings(path))
    return headings


def source_paths(root: Path) -> list[Path]:
    """追跡しているファイルと未追跡のファイルから、対象のソースを返す。"""
    output = subprocess.check_output(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", *SOURCE_ROOTS],
        cwd=root,
    )
    paths: list[Path] = []
    for name in sorted(set(output.decode("utf-8", errors="surrogateescape").split("\0")) - {""}):
        path = Path(name)
        if any(path.parts[: len(parts)] == parts for parts in EXCLUDED_SOURCE_DIRS):
            continue
        if (root / path).is_file() and not (root / path).is_symlink():
            paths.append(path)
    return paths


def prose_blocks(text: str):
    """コメントの前置きが変わるところで区切ったブロックを返す。"""
    offset = joined = 0
    previous = ""
    contents: list[str] = []
    lines: list[BlockLine] = []
    for number, line in enumerate(text.splitlines(keepends=True), 1):
        prefix = COMMENT_PREFIX.match(line)
        start = prefix.end() if prefix else len(line) - len(line.lstrip(" \t"))
        body = line[start:].rstrip()
        kind = prefix[1] if prefix else ""
        if lines and (not body or kind != previous):
            yield "\n".join(contents), lines
            contents, lines, joined = [], [], 0
        if body:
            contents.append(body)
            lines.append(BlockLine(joined, offset + start, number))
            joined += len(body) + 1
        previous = kind
        offset += len(line)
    if lines:
        yield "\n".join(contents), lines


def references(text: str):
    """章を伴う「」の参照を、ブロックをまたいで返す。"""
    for block, lines in prose_blocks(text):
        if "「" not in block:
            continue
        explicit = {match.end(): match[1] for match in CHAPTER_PREFIX.finditer(block)}
        starts = [line.joined for line in lines]
        previous = None
        previous_chapter = ""
        recent_chapter = ""
        for quote in BLOCK_QUOTE.finditer(block):
            gap = block[previous.end() : quote.start()] if previous else block[: quote.start()]
            chapter = explicit.get(quote.start(), "")
            if not chapter:
                if previous_chapter and CONTINUATION.fullmatch(gap):
                    chapter = previous_chapter
                elif SAME_CHAPTER.search(gap):
                    chapter = recent_chapter
                elif previous_chapter and NESTED.fullmatch(gap):
                    chapter = previous_chapter
            start = quote.start(1)
            first = lines[bisect_right(starts, start) - 1]
            parts = [part.strip() for part in quote[1].splitlines()]
            names = (" ".join(parts), "".join(parts))
            yield chapter, names, first.number
            previous = quote
            previous_chapter = chapter
            recent_chapter = chapter or recent_chapter


def check_references(root: Path, errors: list[str]) -> int:
    headings = chapter_headings(root)
    count = 0
    for relative in source_paths(root):
        text = (root / relative).read_bytes().decode("utf-8", errors="surrogateescape")
        for chapter, names, line in references(text):
            if not chapter:
                continue
            if chapter in BENITOITE_CHAPTERS:
                continue
            count += 1
            if chapter not in headings:
                errors.append(f"{relative}:{line}: unknown design chapter: {chapter}")
                continue
            if not any(name in headings[chapter] for name in names):
                errors.append(f"{relative}:{line}: heading not found: {chapter} {names[0]}")
    if not count:
        errors.append("no design heading references found")
    return count


def check_pairs(root: Path, errors: list[str]) -> None:
    english = design_paths(root, "en")
    japanese = design_paths(root, "ja")
    for relative in sorted(set(english) - set(japanese)):
        errors.append(f"docs/ja/design/{relative}: missing Japanese translation")
    for relative in sorted(set(japanese) - set(english)):
        errors.append(f"docs/design/{relative}: missing English original")
    for relative in sorted(set(english) & set(japanese)):
        en = design_headings(english[relative])
        ja = design_headings(japanese[relative])
        if len(en) != len(ja):
            errors.append(
                f"{relative}: heading count differs: English {len(en)}, Japanese {len(ja)}"
            )
            continue
        for index, ((en_level, en_text, _), (ja_level, ja_text, _)) in enumerate(zip(en, ja)):
            if en_level != ja_level:
                errors.append(
                    f"{relative}: heading {index + 1} level differs: "
                    f"English {en_level} ({en_text}), Japanese {ja_level} ({ja_text})"
                )


def check_blobs(root: Path, errors: list[str]) -> None:
    english = design_paths(root, "en")
    for relative, path in sorted(design_paths(root, "ja").items()):
        text = path.read_text(encoding="utf-8")
        match = BLOB.search(text)
        if not match:
            errors.append(f"docs/ja/design/{relative}: translation source blob not found")
            continue
        if relative not in english:
            errors.append(f"docs/ja/design/{relative}: English original not found")
            continue
        actual = subprocess.check_output(
            ["git", "hash-object", "--", str(english[relative])], cwd=root
        ).decode().strip()
        if match[1] != actual:
            errors.append(
                f"docs/ja/design/{relative}: translation source blob differs: "
                f"{match[1]} (expected {actual})"
            )


def github_anchor(text: str) -> str:
    """GitHub の見出しのアンカーを、重複の判定に要る範囲で作る。"""
    anchor = text.strip().lower()
    anchor = anchor.replace("`", "")
    anchor = ANCHOR_STRIP.sub("", anchor)
    return anchor.replace(" ", "-")


def check_anchors(root: Path, errors: list[str]) -> None:
    for relative, path in sorted(design_paths(root, "en").items()):
        seen: dict[str, int] = {}
        duplicates: dict[str, list[int]] = {}
        for _, text, line in design_headings(path):
            anchor = github_anchor(text)
            if anchor in seen:
                duplicates.setdefault(anchor, [seen[anchor]]).append(line)
            else:
                seen[anchor] = line
        for anchor, lines in sorted(duplicates.items()):
            errors.append(
                f"docs/design/{relative}: duplicate anchor #{anchor} at lines "
                + ", ".join(str(line) for line in lines)
            )


def main() -> int:
    root = ROOT
    if len(sys.argv) == 3 and sys.argv[1] == "--root":
        root = Path(sys.argv[2]).resolve()
    elif len(sys.argv) != 1:
        print("Usage: check_design_refs.py [--root <dir>]", file=sys.stderr)
        return 2
    errors: list[str] = []
    count = check_references(root, errors)
    check_pairs(root, errors)
    check_blobs(root, errors)
    check_anchors(root, errors)
    for error in errors:
        print(f"ERROR: {error}", file=sys.stderr)
    print(f"Design references: {count} checked, {len(errors)} errors")
    return int(bool(errors))


if __name__ == "__main__":
    raise SystemExit(main())
