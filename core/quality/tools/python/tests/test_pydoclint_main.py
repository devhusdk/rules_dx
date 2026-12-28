"""Tests for the pydoclint entry point."""

import os
import pathlib
import subprocess
import sys

import pytest

DIRTY = '''def add(first: int) -> int:
    """Add one.

    Parameters
    ----------
    second : int
        Not an argument.

    Returns
    -------
    int
        The sum.
    """
    return first + 1
'''


def run(directory: pathlib.Path, name: str, config: str) -> tuple[int, str]:
    """Check one file with documented arguments that do not match."""
    path = directory / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(DIRTY, encoding="utf-8")
    (directory / "config.toml").write_text(
        f"[tool.pydoclint]\n{config}", encoding="utf-8"
    )
    code = (
        "import sys, pydoclint_main\n"
        "sys.argv = ['pydoclint'] + sys.argv[1:]\n"
        "pydoclint_main.main()\n"
    )
    proc = subprocess.run(
        [sys.executable, "-c", code, "--quiet", "--config", "config.toml", name],
        cwd=directory,
        env={**os.environ, "PYTHONPATH": os.pathsep.join(sys.path)},
        capture_output=True,
        check=False,
        text=True,
    )
    return proc.returncode, proc.stderr


class TestPydoclintMain:
    """Which files the wrapper checks."""

    @pytest.mark.parametrize(
        "name", ["src/a.py", ".github/scripts/a.py", "lib/my.tox/a.py"]
    )
    def test_every_named_file_is_checked(
        self, tmp_path: pathlib.Path, name: str
    ) -> None:
        """No path is skipped because of what it is called."""
        code, stderr = run(tmp_path, name, "")
        assert code == 1
        assert name in stderr
        assert "DOC103" in stderr

    def test_configured_exclude_still_applies(self, tmp_path: pathlib.Path) -> None:
        """An exclude in the bound config keeps its meaning."""
        assert run(tmp_path, "src/a.py", 'exclude = "src"\n') == (0, "")
