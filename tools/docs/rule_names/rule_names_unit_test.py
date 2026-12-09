"""Tests for reading the runfiles manifest in rule_names."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import rule_names


class ManifestEntryTest(unittest.TestCase):
    """Check how runfiles manifest lines split into key and target."""

    def test_plain_line_splits_at_the_first_space(self) -> None:
        """Keep the rest of a plain line as the target."""
        assert rule_names.manifest_entry("_main/a /x/a\n") == ("_main/a", "/x/a")

    def test_escaped_line_is_unescaped(self) -> None:
        """Unescape both halves of a line that starts with a space."""
        line = " _main/a /home/J\\sD\\bq\n"
        assert rule_names.manifest_entry(line) == ("_main/a", "/home/J D\\q")


if __name__ == "__main__":
    unittest.main()
