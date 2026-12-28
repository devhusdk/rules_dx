"""The shipped ruff config selects rules one by one."""

import os
import re
import tomllib
from pathlib import Path

RULE_CODE = re.compile(r"[A-Z]+[0-9]{3,4}")


class TestExclusions:
    """Reads config.toml and checks its rule list."""

    def setup_method(self) -> None:
        """Load the shipped config."""
        path = Path(os.environ["RUFF_TOML"])
        self.lint = tomllib.loads(path.read_text(encoding="utf-8"))["lint"]

    def test_selects_single_rules(self) -> None:
        """Every selected entry is one rule code, not a group or prefix."""
        groups = [code for code in self.lint["select"] if not RULE_CODE.fullmatch(code)]
        assert not groups, groups
