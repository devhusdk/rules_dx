"""Tests for shipped index."""

import ast
import os
from pathlib import Path

EXTENSION = "py/private/interpreter/extension.bzl"


def extension_path() -> str:
    """Return the path of extension.bzl among the files of its bzl_library."""
    paths = [
        path
        for path in os.environ["PY_EXTENSION_LIBRARY"].split()
        if path.endswith("/" + EXTENSION)
    ]
    assert len(paths) == 1, paths
    return paths[0]


def load_labels(source: str) -> list[str]:
    """Return the label of each load() statement in the Starlark source."""
    return [
        node.value.args[0].value
        for node in ast.parse(source).body
        if isinstance(node, ast.Expr)
        and isinstance(node.value, ast.Call)
        and isinstance(node.value.func, ast.Name)
        and node.value.func.id == "load"
        and isinstance(node.value.args[0], ast.Constant)
        and isinstance(node.value.args[0].value, str)
    ]


def extension_loads() -> list[str]:
    """Return the load labels of extension.bzl."""
    return load_labels(Path(extension_path()).read_text(encoding="utf-8"))


def repo_path(label: str, package: str) -> str:
    """Return the repository-relative path of a load label in the same repository."""
    path, _, name = label.partition(":")
    return (path.removeprefix("//") if path else package) + "/" + name


class TestShippedIndex:
    """Tests for the pinned index rules_py ships after the patch."""

    def test_patched_loads_stay_inside_the_repo(self) -> None:
        """Check the patched extension loads the index without the main-repo label."""
        labels = [
            label
            for label in extension_loads()
            if label.endswith(":pinned_pbs_index.bzl")
        ]
        assert labels, "the extension does not load the pinned index"
        assert not any(label.startswith("@@//") for label in labels), (
            "a consumer resolves @@// to itself"
        )

    def test_extension_library_carries_every_load(self) -> None:
        """Check the extension's bzl_library carries each rules_py file the extension loads."""
        root = extension_path().removesuffix(EXTENSION)
        carried = {
            path.removeprefix(root)
            for path in os.environ["PY_EXTENSION_LIBRARY"].split()
            if path.startswith(root)
        }
        loaded = {
            repo_path(label, "py/private/interpreter")
            for label in extension_loads()
            if not label.startswith("@")
        }
        assert "py/private/interpreter/pinned_pbs_index.bzl" in loaded
        assert loaded - carried == set(), (
            "add the files to the bzl_library deps of @rules_py//py/private/interpreter:extension"
        )
