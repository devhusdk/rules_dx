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
TWO = UNPARSABLE.format(arguments="a, b")
ONE = UNPARSABLE.format(arguments="a")
REMOVED = "pkg.sub: Public object was removed"
UNCHECKED = "could not check pkg.sub: "


def write(root: pathlib.Path, files: Mapping[str, str | bytes]) -> str:
    """Write one version of the package and return its search path."""
    for name, text in {"__init__.py": "", **files}.items():
        path = root / "pkg" / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(text.encode() if isinstance(text, str) else text)
    return str(root)


def compare(
    root: pathlib.Path,
    old: Mapping[str, str | bytes],
    new: Mapping[str, str | bytes],
) -> list[str]:
    """Return the report lines between two versions of the package."""
    return griffe_check.breaking_lines(
        "pkg", None, [write(root / "new", new)], [write(root / "old", old)]
    )


class TestEncodings:
    """Sources that are not plain UTF-8."""

    @pytest.mark.parametrize(
        ("header", "encoding"),
        [
            ("", "utf-8-sig"),
            ("# coding: latin-1\n", "latin-1"),
            ("# coding: cp1252\n", "cp1252"),
        ],
    )
    def test_declared_encoding_is_compared(
        self, tmp_path: pathlib.Path, header: str, encoding: str
    ) -> None:
        """A change is found, and a compatible change is not reported."""
        old, same, new = (
            {"sub.py": f"{header}{text}  # \u00e9\n".encode(encoding)}
            for text in (
                "def f(a, b): ...",
                "def f(a, b, c=1): ...",
                "def f(a): ...",
            )
        )
        assert compare(tmp_path / "same", old, same) == []
        lines = compare(tmp_path / "new", old, new)
        assert [line.partition(": ")[2] for line in lines] == [
            "pkg.sub.f: Parameter was removed"
        ]


class TestUnparsableModules:
    """Modules griffe leaves out of the comparison."""

    @pytest.mark.parametrize(
        ("old", "new"),
        [
            ({"sub.py": TWO}, {"sub.py": ONE}),
            ({"sub.py": TWO}, {"sub.py": "def f(a): ..."}),
            ({"sub.py": "def f(a, b): ..."}, {"sub.py": ONE}),
            ({"sub/__init__.py": TWO}, {"sub/__init__.py": ONE}),
        ],
    )
    def test_changed_module_is_not_checked(
        self, tmp_path: pathlib.Path, old: dict[str, str], new: dict[str, str]
    ) -> None:
        """A module that cannot be read on one side is neither compatible nor breaking."""
        lines = compare(tmp_path, old, new)
        assert [line.startswith(UNCHECKED) for line in lines] == [True]
        assert "pkg.sub, line 2: " in lines[0]
        assert 'api_compat = "warn"' in lines[0]

    def test_unreadable_package_hides_its_modules(self, tmp_path: pathlib.Path) -> None:
        """A changed module below an unparsable `__init__.py` is not checked."""
        lines = compare(
            tmp_path,
            {"sub/__init__.py": ONE, "sub/a.py": "def f(a, b): ..."},
            {"sub/__init__.py": ONE, "sub/a.py": "def f(a): ..."},
        )
        assert [line.startswith("could not check pkg.sub.a: ") for line in lines] == [
            True
        ]

    def test_unparsable_top_module_is_not_checked(self, tmp_path: pathlib.Path) -> None:
        """Griffe cannot load the package at all."""
        for old, new in ((ONE, ""), ("", ONE)):
            lines = compare(
                tmp_path / str(len(old)), {"__init__.py": old}, {"__init__.py": new}
            )
            assert [line.startswith("could not check pkg: ") for line in lines] == [
                True
            ]

    def test_removed_module_is_breaking(self, tmp_path: pathlib.Path) -> None:
        """Removing a module needs no comparison of its source."""
        for text in (ONE, "def f(a): ..."):
            lines = compare(tmp_path / str(len(text)), {"sub.py": text}, {})
            assert [line.endswith(REMOVED) for line in lines] == [True]

    @pytest.mark.parametrize("name", ["_vendor.py", "_vendor/sub.py"])
    @pytest.mark.parametrize("new", [ONE, "def f(a): ...", None])
    def test_private_module_passes(
        self, tmp_path: pathlib.Path, name: str, new: str | None
    ) -> None:
        """Griffe ignores changes in a private module, also one used internally."""
        top = {
            "__init__.py": "from ._vendor import f\n",
            "_vendor/__init__.py": "",
        }
        if name == "_vendor.py":
            del top["_vendor/__init__.py"]
        kept = {} if new is None else {name: new}
        assert compare(tmp_path, {**top, name: TWO}, {**top, **kept}) == []

    @pytest.mark.parametrize(
        "top",
        [
            "from ._impl import f\n__all__ = ['f']\n",
            "from ._impl import *\n__all__ = ['f']\n",
            "from ._other import f\n__all__ = ['f']\n",
            "from ._impl import f\nclass C(f): ...\n",
        ],
    )
    @pytest.mark.parametrize(
        ("old", "new"), [(TWO, ONE), ("class f:\n    def g(self): ...\n", ONE)]
    )
    def test_private_module_behind_a_public_name_is_not_checked(
        self, tmp_path: pathlib.Path, top: str, old: str, new: str
    ) -> None:
        """A private module counts when a public name comes from it."""
        files = {"__init__.py": top, "_other.py": "from ._impl import f\n"}
        lines = compare(
            tmp_path, {**files, "_impl.py": old}, {**files, "_impl.py": new}
        )
        assert [line.startswith("could not check pkg._impl: ") for line in lines] == [
            True
        ]

    @pytest.mark.parametrize("name", ["sub.py", "sub/__init__.py"])
    def test_module_without_changes_passes(
        self, tmp_path: pathlib.Path, name: str
    ) -> None:
        """The same source on both sides has nothing to compare."""
        assert compare(tmp_path, {name: ONE}, {name: ONE}) == []

    def test_new_module_passes(self, tmp_path: pathlib.Path) -> None:
        """A module that the old version does not have cannot break it."""
        assert compare(tmp_path, {}, {"sub.py": ONE}) == []

    def test_file_outside_the_api_passes(self, tmp_path: pathlib.Path) -> None:
        """A file in a folder without `__init__.py` cannot be imported from the package."""
        assert (
            compare(
                tmp_path,
                {"templates/a.py": ONE},
                {"templates/a.py": UNPARSABLE.format(arguments="")},
            )
            == []
        )
