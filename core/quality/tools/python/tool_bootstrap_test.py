"""Covers the runfiles fallback that keeps the pinned wheels importable."""

import importlib
import os
import pathlib
import sys
import tempfile
import unittest
from collections.abc import Iterable
from typing import override

sys.path.insert(0, str(pathlib.Path(__file__).absolute().parent))

import pytest
from tool_bootstrap import import_tool, site_packages

PROBE = "dx_bootstrap_probe"


def link_directory(link: pathlib.Path, target: pathlib.Path) -> None:
    """Link a directory; Windows falls back to a junction, which needs no privilege."""
    try:
        link.symlink_to(target, target_is_directory=True)
    except OSError:
        if sys.platform != "win32":
            raise
        importlib.import_module("_winapi").CreateJunction(str(target), str(link))


class BootstrapTestCase(unittest.TestCase):
    """Isolates the manifest variable, the import path and the probe."""

    @override
    def setUp(self) -> None:
        """Take a private root, import path and probe identity."""
        self.saved_env = os.environ.pop("RUNFILES_MANIFEST_FILE", None)
        self.saved_dir = os.environ.pop("RUNFILES_DIR", None)
        self.saved_path = list(sys.path)
        sys.modules.pop(PROBE, None)
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = pathlib.Path(temporary.name)

    @override
    def tearDown(self) -> None:
        """Restores everything setUp took."""
        os.environ.pop("RUNFILES_MANIFEST_FILE", None)
        if self.saved_env is not None:
            os.environ["RUNFILES_MANIFEST_FILE"] = self.saved_env
        if self.saved_dir is not None:
            os.environ["RUNFILES_DIR"] = self.saved_dir
        sys.path[:] = self.saved_path
        sys.modules.pop(PROBE, None)

    def manifest(self, lines: Iterable[str]) -> pathlib.Path:
        """Write a runfiles manifest and points the environment at it."""
        path = self.root / "MANIFEST"
        path.write_text("".join(line + "\n" for line in lines), encoding="utf-8")
        os.environ["RUNFILES_MANIFEST_FILE"] = str(path)
        return path

    def site_packages_dir(self, name: str = "venv") -> pathlib.Path:
        """Create and return a site-packages directory under a venv."""
        path = self.root / name / "site-packages"
        path.mkdir(parents=True)
        return path


class SitePackagesTest(BootstrapTestCase):
    """Checks which manifest entries become import roots."""

    def test_no_manifest_variable_yields_nothing(self) -> None:
        """A launcher without a manifest has no runfiles to scan."""
        assert site_packages() == []

    def test_unreadable_manifest_yields_nothing(self) -> None:
        """A manifest path that cannot be read is not an error."""
        os.environ["RUNFILES_MANIFEST_FILE"] = str(self.root / "absent")
        assert site_packages() == []

    def test_absolute_wheel_entry_yields_its_site_packages(self) -> None:
        """An absolute target contributes the site-packages holding it."""
        site = self.site_packages_dir()
        self.manifest([f"wheels/yamllint {site}/yamllint/__init__.py"])
        assert site_packages() == [site]

    def test_repeated_entries_yield_one_site_packages(self) -> None:
        """Every wheel in one venv resolves to the same import root."""
        site = self.site_packages_dir()
        self.manifest(
            [
                f"wheels/yamllint {site}/yamllint/__init__.py",
                f"wheels/djlint {site}/djlint/__init__.py",
            ]
        )
        assert site_packages() == [site]

    def test_target_holding_a_space_survives(self) -> None:
        """A workspace path with a space is one target, not two columns."""
        site = self.root / "work space" / "venv" / "site-packages"
        site.mkdir(parents=True)
        self.manifest([f"wheels/yamllint {site}/yamllint/__init__.py"])
        assert site_packages() == [site]

    def test_runfiles_dir_follows_symlinked_repositories(self) -> None:
        """A repository linked into the runfiles tree still contributes its wheels."""
        external = self.root / "external" / "venv" / "site-packages"
        external.mkdir(parents=True)
        runfiles = self.root / "tool.runfiles"
        runfiles.mkdir()
        link_directory(runfiles / "wheels", self.root / "external")
        os.environ["RUNFILES_DIR"] = str(runfiles)
        assert site_packages() == [runfiles / "wheels" / "venv" / "site-packages"]

    def test_relative_targets_are_skipped(self) -> None:
        """The unmaterialized Windows link tree cannot be resolved."""
        self.site_packages_dir()
        self.manifest(["wheels/yamllint ../venv/lib/site-packages/yamllint/x.py"])
        assert site_packages() == []

    def test_entry_without_a_target_is_skipped(self) -> None:
        """A manifest line carrying no path contributes nothing."""
        self.manifest(["", "bare-name", "   "])
        assert site_packages() == []

    def test_target_outside_site_packages_is_skipped(self) -> None:
        """Only ancestors actually named site-packages are import roots."""
        other = self.root / "venv" / "lib"
        other.mkdir(parents=True)
        self.manifest([f"wheels/yamllint {other}/yamllint.py"])
        assert site_packages() == []

    def test_install_root_yields_the_site_packages_below_it(self) -> None:
        """A wheel named by its install root still becomes an import root."""
        install = self.root / "pydoclint" / "actual_install.install"
        site = install / "lib" / "python3.12" / "site-packages"
        site.mkdir(parents=True)
        self.manifest([f"rules_py++uv+whl_install {install}"])
        assert site_packages() == [site]

    def test_nearest_site_packages_ancestor_wins(self) -> None:
        """A nested venv does not drag its outer site-packages in."""
        outer = self.site_packages_dir()
        nested = outer / "inner" / "site-packages"
        nested.mkdir(parents=True)
        self.manifest([f"wheels/yamllint {nested}/yamllint/__init__.py"])
        assert site_packages() == [nested]


class ImportToolTest(BootstrapTestCase):
    """Checks when the fallback runs and what it leaves behind."""

    def test_importable_module_leaves_the_import_path_alone(self) -> None:
        """The fallback only pays for itself when the graph is missing."""
        before = list(sys.path)
        assert import_tool("json", "dumps") is __import__("json").dumps
        assert sys.path == before

    def test_missing_graph_is_retried_through_the_manifest(self) -> None:
        """A wheel reachable only from the manifest still imports."""
        site = self.site_packages_dir()
        (site / (PROBE + ".py")).write_text("VALUE = 'wired'\n", encoding="utf-8")
        self.manifest([f"wheels/probe {site}/{PROBE}.py"])
        assert import_tool(PROBE, "VALUE") == "wired"
        assert sys.path[0] == str(site)

    def test_missing_graph_without_a_manifest_still_raises(self) -> None:
        """Nothing to wire in means the original error stands."""
        with pytest.raises(ModuleNotFoundError):
            import_tool(PROBE, "VALUE")


if __name__ == "__main__":
    unittest.main()
