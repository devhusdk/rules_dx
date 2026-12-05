"""Pins the rules the shipped ruff config leaves out."""

import os
import tomllib
import unittest
from pathlib import Path
from typing import override

REENABLED = ["D416", "E501", "ISC001", "ISC002"]
PREVIEW_ONLY = ["E111", "E114", "E117"]


class ExclusionsTest(unittest.TestCase):
    """Reads config.toml and checks its exclusion list."""

    @override
    def setUp(self) -> None:
        """Load the shipped config."""
        path = Path(os.environ["RUFF_TOML"])
        self.lint = tomllib.loads(path.read_text(encoding="utf-8"))["lint"]

    def test_selects_every_rule(self) -> None:
        """The config selects ALL."""
        assert self.lint["select"] == ["ALL"]

    def test_reenabled_rules_stay_on(self) -> None:
        """Rules that catch real mistakes are not ignored."""
        assert not set(REENABLED) & set(self.lint["ignore"])

    def test_preview_only_rules_are_not_listed(self) -> None:
        """Ignoring a preview-only rule does nothing."""
        assert not set(PREVIEW_ONLY) & set(self.lint["ignore"])


if __name__ == "__main__":
    unittest.main()
