"""Covers the argument parsing and exit code of the griffe check driver."""

import pathlib
import sys
from collections.abc import Mapping
from unittest import mock

sys.path.insert(0, str(pathlib.Path(__file__).absolute().parent))

import griffe_check
import pytest


class TestGriffeCheck:
    """Runs the driver with the library call replaced."""

    def test_arguments_reach_the_library(self) -> None:
        """The ref and search directory are passed through."""
        with mock.patch.object(
            griffe_check, "breaking_lines", return_value=[]
        ) as lines:
            code = griffe_check.main(
                ["check", "pkg", "--against", "v1.2.0", "--search", "src"]
            )
        assert code == 0
        lines.assert_called_once_with("pkg", "v1.2.0", ["src"], None)

    def test_old_search_replaces_the_ref(self) -> None:
        """An extracted old wheel can stand in for a git ref."""
        with mock.patch.object(
            griffe_check, "breaking_lines", return_value=[]
        ) as lines:
            code = griffe_check.main(
                ["check", "pkg", "--old-search", "old", "--search", "new"]
            )
        assert code == 0
        lines.assert_called_once_with("pkg", None, ["new"], ["old"])

    def test_breaking_change_exits_one(self) -> None:
        """Any breaking line fails the check."""
        with mock.patch.object(
            griffe_check, "breaking_lines", return_value=["a.py:1: a.f: x"]
        ):
            code = griffe_check.main(
                ["check", "pkg", "--against", "v1", "--search", "src"]
            )
        assert code == 1


UNPARSABLE = "def f({arguments}): ...\ndef (\n"


def write(root: pathlib.Path, files: Mapping[str, str]) -> str:
    """Write one version of the package and return its search path."""
    for name, text in {"__init__.py": "", **files}.items():
        path = root / "pkg" / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
    return str(root)


class TestUnparsableModules:
    """Modules griffe leaves out of the comparison."""

    @pytest.mark.parametrize(
        "new",
        [
            {"sub.py": UNPARSABLE.format(arguments="a")},
            {"sub.py": "def f(a): ..."},
            {},
        ],
    )
    def test_changed_module_is_reported(
        self, tmp_path: pathlib.Path, new: dict[str, str]
    ) -> None:
        """A module whose old version cannot be read is not taken as compatible."""
        old = write(tmp_path / "old", {"sub.py": UNPARSABLE.format(arguments="a, b")})
        lines = griffe_check.breaking_lines(
            "pkg", None, [write(tmp_path / "new", new)], [old]
        )
        assert [": pkg.sub: " in line for line in lines] == [True]

    @pytest.mark.parametrize("name", ["sub.py", "sub/__init__.py"])
    def test_module_without_changes_passes(
        self, tmp_path: pathlib.Path, name: str
    ) -> None:
        """The same source on both sides has nothing to compare."""
        files = {name: UNPARSABLE.format(arguments="a")}
        old, new = write(tmp_path / "old", files), write(tmp_path / "new", files)
        assert griffe_check.breaking_lines("pkg", None, [new], [old]) == []

    def test_file_outside_the_api_passes(self, tmp_path: pathlib.Path) -> None:
        """A file in a folder without `__init__.py` cannot be imported from the package."""
        old = write(
            tmp_path / "old", {"templates/a.py": UNPARSABLE.format(arguments="a")}
        )
        new = write(
            tmp_path / "new", {"templates/a.py": UNPARSABLE.format(arguments="")}
        )
        assert griffe_check.breaking_lines("pkg", None, [new], [old]) == []
