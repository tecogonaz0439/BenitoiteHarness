"""設計書の参照の照合が、正しい入力を通り、壊した入力を落とすことを確かめる。"""

from __future__ import annotations

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


SCRIPT = Path(__file__).with_name("check_design_refs.py")
EN_CHAPTER = "docs/design/00-overview/00-01-goals.md"
JA_CHAPTER = "docs/ja/design/00-overview/00-01-goals.md"
EN_TEXT = """# Goals and design principles

## Purpose and scope

## Background
"""
VALID_REF = "（設計書 " + "00-01" + "「Purpose and scope」）"
BENITOITE_REF = "（Benitoite の設計書 " + "06-06" + "「Skill evaluation」）"
JA_HEADINGS = """## 目的と範囲

## 前提
"""


class DesignReferenceCheckTests(unittest.TestCase):
    def setUp(self) -> None:
        self.directory = tempfile.TemporaryDirectory()
        self.root = Path(self.directory.name)
        subprocess.run(["git", "init", "-q"], cwd=self.root, check=True)
        (self.root / "docs/design/00-overview").mkdir(parents=True)
        (self.root / "docs/ja/design/00-overview").mkdir(parents=True)
        (self.root / "crates").mkdir()
        (self.root / EN_CHAPTER).write_text(EN_TEXT, encoding="utf-8")
        self.write_japanese()
        (self.root / "crates/example.rs").write_text(
            "//! 例" + VALID_REF + "。\n", encoding="utf-8"
        )

    def tearDown(self) -> None:
        self.directory.cleanup()

    def blob(self) -> str:
        return subprocess.check_output(
            ["git", "hash-object", "--", EN_CHAPTER], cwd=self.root, text=True
        ).strip()

    def write_japanese(self, headings: str = JA_HEADINGS, blob: str | None = None) -> None:
        note = (
            "> この文書は、[英語版](../../../design/00-overview/00-01-goals.md)"
            "（`docs/design/00-overview/00-01-goals.md`）の日本語の訳である。"
            f"訳の元: 英語版 `docs/design/00-overview/00-01-goals.md`（blob `{blob or self.blob()}`）。"
            "英語版を正とし、食い違うときは英語版に従う。\n\n"
        )
        (self.root / JA_CHAPTER).write_text(
            "# 目的と設計原則\n\n" + note + headings, encoding="utf-8"
        )

    def run_check(self) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, "-I", str(SCRIPT), "--root", str(self.root)],
            capture_output=True,
            text=True,
        )

    def assert_fails(self, keyword: str) -> None:
        result = self.run_check()
        self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn(keyword, result.stderr)

    def test_valid_tree_passes(self) -> None:
        result = self.run_check()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("0 errors", result.stdout)

    def test_unknown_heading_fails(self) -> None:
        (self.root / "crates/example.rs").write_text(
            "//! （設計書 " + "00-01" + "「" + "存在しない見出し" + "」）。\n", encoding="utf-8"
        )
        self.assert_fails("heading not found")

    def test_unknown_chapter_fails(self) -> None:
        (self.root / "crates/example.rs").write_text(
            "//! （設計書 " + "09-09" + "「Purpose and scope」）。\n", encoding="utf-8"
        )
        self.assert_fails("unknown design chapter")

    def test_benitoite_reference_is_ignored(self) -> None:
        (self.root / "crates/example.rs").write_text(
            "//! " + VALID_REF + "、" + BENITOITE_REF + "。\n",
            encoding="utf-8",
        )
        result = self.run_check()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_multiline_heading_passes(self) -> None:
        (self.root / "crates/example.rs").write_text(
            "//! （設計書 " + "00-01" + "「" + "Purpose and\n" + "//! scope" + "」）。\n", encoding="utf-8"
        )
        result = self.run_check()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_missing_translation_fails(self) -> None:
        (self.root / JA_CHAPTER).unlink()
        self.assert_fails("missing Japanese translation")

    def test_heading_count_differs_fails(self) -> None:
        self.write_japanese(JA_HEADINGS + "\n## 追加\n")
        self.assert_fails("heading count differs")

    def test_heading_level_differs_fails(self) -> None:
        self.write_japanese("### 目的と範囲\n\n## 前提\n")
        self.assert_fails("level differs")

    def test_blob_differs_fails(self) -> None:
        self.write_japanese(blob="0" * 40)
        self.assert_fails("translation source blob differs")

    def test_duplicate_anchor_fails(self) -> None:
        (self.root / EN_CHAPTER).write_text(
            EN_TEXT + "\n## Purpose and scope\n", encoding="utf-8"
        )
        self.write_japanese(JA_HEADINGS + "\n## 目的と範囲\n")
        self.assert_fails("duplicate anchor")


if __name__ == "__main__":
    unittest.main()
