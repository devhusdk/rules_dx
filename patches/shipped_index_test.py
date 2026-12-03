# Copyright 2026 devhusdk
"""Tests for shipped index."""

import os
import unittest
from pathlib import Path
from typing import override


def read(var: str) -> str:
    """Return the text of the file named by the environment variable."""
    return Path(os.environ[var]).read_text(encoding="utf-8")


def block(lines: list[str], name: str) -> list[str]:
    """Return the lines of the `name = {...}` block."""
    start = lines.index(name + " = {")
    end = start
    while lines[end] != "}":
        end += 1
    return lines[start : end + 1]


def added_file(patch: str, path: str) -> list[str]:
    """Return the lines the patch adds as the new file `path`."""
    section = patch.split("+++ b/" + path + "\n", 1)[1].split("\ndiff --git ", 1)[0]
    return [line[1:] for line in section.splitlines() if line.startswith("+")]


class ShippedIndexTest(unittest.TestCase):
    """Tests for shipped index."""

    @override
    def setUp(self) -> None:
        """Load the toolchain index source."""
        self.source = read("TOOLCHAIN_INDEXES").splitlines()

    def check(self, var: str, path: str, name: str) -> None:
        """Check the patch in var adds the source block name to path."""
        patch = read(var)
        assert block(added_file(patch, path), name) == block(self.source, name), (
            "regenerate the patch's new file from core/modules/toolchain_indexes.bzl"
        )
        assert "@@//" not in patch, "a consumer resolves @@// to itself"

    def test_pbs_index_matches_source(self) -> None:
        """Check pbs index matches source."""
        self.check(
            "PY_PATCH", "py/private/interpreter/pinned_pbs_index.bzl", "PBS_INDEX"
        )


if __name__ == "__main__":
    unittest.main()
