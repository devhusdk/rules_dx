"""Checks a venv whose files Bazel delivers as regular files instead of symlinks."""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from typing import override

import first_party

PROBE = """
import json, os, sys
import first_party
print(json.dumps({
    "module": first_party.NAME,
    "prefix": sys.prefix,
    "base_prefix": sys.base_prefix,
    "executable": sys.executable,
    "launcher_env": os.environ.get("__PYVENV_LAUNCHER__"),
}))
"""

NESTED = f"import subprocess, sys; sys.exit(subprocess.call([sys.executable, '-c', {PROBE!r}]))"


def env_without_runfiles(**extra: str) -> dict[str, str]:
    """Return the environment without the test's runfiles variables."""
    return {k: v for k, v in os.environ.items() if "RUNFILES" not in k.upper()} | extra


def copy_runfiles(venv: Path, destination: Path) -> Path:
    """Mirror the runfiles tree that holds the venv, with the venv as regular files."""
    cmd = Path(os.environ["SYSTEMROOT"]) / "System32" / "cmd.exe"
    root = next(p for p in venv.parents if p.name.endswith(".runfiles"))
    source, target = root, destination
    for part in venv.relative_to(root).parts:
        target.mkdir()
        for entry in source.iterdir():
            if entry.name != part and entry.is_dir():
                subprocess.run(
                    [cmd, "/c", "mklink", "/J", target / entry.name, entry],
                    check=True,
                    stdout=subprocess.DEVNULL,
                )
        source, target = source / part, target / part
    shutil.copytree(source, target, symlinks=False)
    return target


class RegularFilesTest(unittest.TestCase):
    """Direct starts of the copied venv's python.exe."""

    @classmethod
    @override
    def setUpClass(cls) -> None:
        """Copy the test's own venv."""
        tmp = os.environ["TEST_TMPDIR"]
        cls.other_dir = tempfile.mkdtemp(dir=tmp)
        cls.venv = copy_runfiles(
            Path(sys.prefix), Path(tempfile.mkdtemp(dir=tmp)) / "t.runfiles"
        )

    def probe(self, python: str, code: str, env: dict[str, str]) -> None:
        """Run the code with a venv python and check which venv it ran in."""
        result = subprocess.run(
            [self.venv / "bin" / python, "-c", code],
            cwd=self.other_dir,
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )
        assert result.returncode == 0, result.stdout + result.stderr
        child = json.loads(result.stdout)
        assert Path(child["prefix"]).samefile(self.venv), child
        assert Path(child["executable"]).samefile(self.venv / "bin" / "python.exe"), (
            child
        )
        assert not Path(child["base_prefix"]).samefile(self.venv), child
        assert child["launcher_env"] is None
        assert child["module"] == first_party.NAME

    def test_bin_entries_are_regular_files(self) -> None:
        """The copy has no symlink that could hide a broken launcher."""
        for entry in (self.venv / "bin").iterdir():
            assert not entry.is_symlink(), entry

    def test_every_python_name(self) -> None:
        """Each name in bin starts the venv."""
        for name in ("python", "python.exe", "python3"):
            with self.subTest(name):
                self.probe(name, PROBE, env_without_runfiles())

    def test_sys_executable_in_a_child(self) -> None:
        """A child started with sys.executable stays in the venv."""
        self.probe("python.exe", NESTED, env_without_runfiles())

    def test_environment_names_other_runfiles(self) -> None:
        """Another binary's runfiles do not redirect the venv."""
        self.probe(
            "python.exe", NESTED, env_without_runfiles(RUNFILES_DIR=self.other_dir)
        )


if __name__ == "__main__":
    unittest.main()
