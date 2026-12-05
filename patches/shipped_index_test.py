"""Tests for shipped index."""

import ast
import os
import re
import unittest
from pathlib import Path
from typing import override


def read(var: str) -> str:
    """Return the text of the file named by the environment variable."""
    return Path(os.environ[var]).read_text(encoding="utf-8")


def added_lines(patch: str, path: str) -> list[str]:
    """Return the lines the patch adds to `path`."""
    section = patch.split("+++ b/" + path + "\n", 1)[1].split("\ndiff --git ", 1)[0]
    return [line[1:] for line in section.splitlines() if line.startswith("+")]


def load_labels(lines: list[str]) -> list[str]:
    """Return the label of each single-line load() statement in the lines."""
    return [m.group(1) for line in lines if (m := re.match(r'load\("([^"]+)"', line))]


def index(source: str, name: str) -> object:
    """Return the literal assigned to `name` in the Starlark source."""
    for node in ast.parse(source).body:
        if isinstance(node, ast.Assign) and [
            target.id for target in node.targets if isinstance(target, ast.Name)
        ] == [name]:
            return ast.literal_eval(node.value)
    msg = name + " is not assigned"
    raise AssertionError(msg)


class ShippedIndexTest(unittest.TestCase):
    """Tests for shipped index."""

    @override
    def setUp(self) -> None:
        """Load the toolchain index source."""
        self.source = read("TOOLCHAIN_INDEXES")

    def check(self, var: str, path: str, name: str) -> None:
        """Check the patch in var adds the source block name to path."""
        added = "\n".join(added_lines(read(var), path))
        assert index(added, name) == index(self.source, name), (
            "regenerate the patch's new file from core/modules/toolchain_indexes.bzl"
        )

    def test_patched_loads_stay_inside_the_repo(self) -> None:
        """Check the patched extension loads the index without the main-repo label."""
        added = added_lines(read("PY_PATCH"), "py/private/interpreter/extension.bzl")
        labels = [
            label
            for label in load_labels(added)
            if label.endswith(":pinned_pbs_index.bzl")
        ]
        assert labels, "the patch adds no load of the pinned index"
        assert not any(label.startswith("@@//") for label in labels), (
            "a consumer resolves @@// to itself"
        )

    def test_pbs_index_matches_source(self) -> None:
        """Check pbs index matches source."""
        self.check(
            "PY_PATCH", "py/private/interpreter/pinned_pbs_index.bzl", "PBS_INDEX"
        )


if __name__ == "__main__":
    unittest.main()
