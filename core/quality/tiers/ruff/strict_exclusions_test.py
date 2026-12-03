# Copyright 2026 devhusdk
"""Pins the rules the strict ruff tier leaves out."""

import os
import tomllib
import unittest
from pathlib import Path

EXPECTED_IGNORES = [
    "COM812",
    "COM819",
    "D203",
    "D206",
    "D213",
    "D300",
    "INP001",
    "Q000",
    "Q001",
    "Q002",
    "Q003",
    "Q004",
    "S603",
    "W191",
]
REENABLED = ["CPY001", "D416", "E501", "ISC001", "ISC002"]
PREVIEW_ONLY = ["E111", "E114", "E117"]


class StrictExclusionsTest(unittest.TestCase):
    """Reads strict.toml and checks its exclusion list."""

    def setUp(self) -> None:
        """Load the strict tier."""
        path = Path(os.environ["STRICT_TOML"])
        self.lint = tomllib.loads(path.read_text(encoding="utf-8"))["lint"]

    def test_selects_every_rule(self) -> None:
        """Strict selects ALL."""
        assert self.lint["select"] == ["ALL"]

    def test_exclusion_list_is_exact(self) -> None:
        """Only rules that conflict with the formatter or each other are left out."""
        assert sorted(self.lint["ignore"]) == EXPECTED_IGNORES

    def test_reenabled_rules_stay_on(self) -> None:
        """Rules that catch real mistakes are not ignored."""
        assert not set(REENABLED) & set(self.lint["ignore"])

    def test_preview_only_rules_are_not_listed(self) -> None:
        """Ignoring a preview-only rule does nothing."""
        assert not set(PREVIEW_ONLY) & set(self.lint["ignore"])

    def test_copyright_pattern_is_left_to_the_consumer(self) -> None:
        """Strict sets no notice pattern, so ruff's default applies to consumers."""
        assert "flake8-copyright" not in self.lint


if __name__ == "__main__":
    unittest.main()
