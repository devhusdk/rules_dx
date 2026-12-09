"""Pins the shape of the shipped ruff rule list."""

import os
import re
import tomllib
import unittest
from pathlib import Path
from typing import override

KEPT = ["COM818", "D417", "ISC001", "ISC002", "RUF100", "W605"]
STYLE_ONLY = ["COM812", "D401", "E501", "Q000", "W291"]
PREVIEW_ONLY = ["E111", "E114", "E117"]
RULE_CODE = re.compile(r"[A-Z]+[0-9]{3,4}")


class ExclusionsTest(unittest.TestCase):
    """Reads config.toml and checks its rule list."""

    @override
    def setUp(self) -> None:
        """Load the shipped config."""
        path = Path(os.environ["RUFF_TOML"])
        self.lint = tomllib.loads(path.read_text(encoding="utf-8"))["lint"]

    def test_selects_single_rules(self) -> None:
        """Every selected entry is one rule code, not a group or prefix."""
        groups = [code for code in self.lint["select"] if not RULE_CODE.fullmatch(code)]
        assert not groups, groups

    def test_has_no_ignore_list(self) -> None:
        """A left-out rule is absent from select, not ignored."""
        assert "ignore" not in self.lint

    def test_bug_catching_rules_stay_on(self) -> None:
        """Rules that catch real mistakes are selected."""
        assert set(KEPT) <= set(self.lint["select"])

    def test_style_only_rules_are_off(self) -> None:
        """Rules the formatter or taste covers are not selected."""
        assert not set(STYLE_ONLY) & set(self.lint["select"])

    def test_preview_only_rules_are_not_listed(self) -> None:
        """Selecting a preview-only rule does nothing."""
        assert not set(PREVIEW_ONLY) & set(self.lint["select"])


if __name__ == "__main__":
    unittest.main()
