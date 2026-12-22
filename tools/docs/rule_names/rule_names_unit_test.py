"""Tests for reading manifests and exported rules in rule_names."""

import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import rule_names


class TestManifestEntry:
    """Check how runfiles manifest lines split into key and target."""

    def test_plain_line_splits_at_the_first_space(self) -> None:
        """Keep the rest of a plain line as the target."""
        assert rule_names.manifest_entry("_main/a /x/a\n") == ("_main/a", "/x/a")

    def test_escaped_line_is_unescaped(self) -> None:
        """Unescape both halves of a line that starts with a space."""
        line = " _main/a /home/J\\sD\\bq\n"
        assert rule_names.manifest_entry(line) == ("_main/a", "/home/J D\\q")


class TestExports:
    """Check which rules the table covers."""

    def test_rules_are_keyed_by_their_load(self) -> None:
        """List rules and macros per file, without providers and extensions."""
        root = Path(tempfile.mkdtemp())
        texts = {
            "lang.json": "{}",
            "defs.bzl": "go_test = _go_test\ngo_library = _go_library\nGoInfo = _G\n",
            "bench.bzl": "def go_bench(name):\n    x = name\n\ndef _own():\n    pass\n",
            "extensions.bzl": "go = module_extension()\n",
        }
        (root / "go").mkdir()
        for name, text in texts.items():
            (root / "go" / name).write_text(text, encoding="utf-8")
        assert rule_names.exports(root) == {
            "@rules_dx//go:bench.bzl": ["go_bench"],
            "@rules_dx//go:defs.bzl": ["go_library", "go_test"],
        }
