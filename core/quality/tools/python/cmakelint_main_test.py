# Copyright 2026 devhusdk
"""Tests for the cmakelint entry point."""

import os
import pathlib
import subprocess
import sys
import tempfile
import unittest

import cmakelint_main
import pytest

CLEAN = "cmake_minimum_required(VERSION 3.20)\n"
USAGE_ERROR_EXIT_CODE = 32
DIRTY = "cmake_minimum_required(VERSION 3.20)\nSET(A b)\n"


def run(directory: str, name: str, text: str, *flags: str) -> tuple[int, str, str]:
    """Run the entry point on one file and return (code, stdout, stderr)."""
    with pathlib.Path(directory, name).open(
        "w", encoding="utf-8", newline=""
    ) as handle:
        handle.write(text)
    code = (
        "import sys, cmakelint_main\n"
        "sys.argv = ['cmakelint'] + sys.argv[1:]\n"
        "sys.exit(cmakelint_main.main())\n"
    )
    proc = subprocess.run(
        [sys.executable, "-c", code, "--config=None", *flags, "--", name],
        cwd=directory,
        env={
            **os.environ,
            "PYTHONPATH": os.pathsep.join(sys.path),
        },
        capture_output=True,
        check=False,
    )
    return (
        proc.returncode,
        proc.stdout.decode("utf-8"),
        proc.stderr.decode("utf-8"),
    )


class CmakelintMainTest(unittest.TestCase):
    """Exit codes and encoding of the cmakelint wrapper."""

    def test_utf8_open_is_strict_utf8(self) -> None:
        """The shim decodes UTF-8 regardless of the locale."""
        with tempfile.TemporaryDirectory() as directory:
            path = pathlib.Path(directory, "a.txt")
            path.write_bytes("é".encode())
            with cmakelint_main.utf8_open(path) as handle:
                assert handle.read() == "é"
            path.write_bytes(b"\xff")
            with (
                pytest.raises(UnicodeDecodeError),
                cmakelint_main.utf8_open(path) as handle,
            ):
                handle.read()

    def test_clean_file_exits_zero(self) -> None:
        """A clean file exits 0 and reports a zero total."""
        with tempfile.TemporaryDirectory() as directory:
            code, out, err = run(directory, "CMakeLists.txt", CLEAN)
        assert (code, out) == (0, "")
        assert "Total Errors: 0" in err

    def test_findings_exit_one(self) -> None:
        """A dirty file exits 1 with path:line findings."""
        with tempfile.TemporaryDirectory() as directory:
            code, out, err = run(directory, "CMakeLists.txt", DIRTY)
        assert code == 1
        assert "CMakeLists.txt:2:" in out
        assert "Total Errors: 1" in err

    def test_usage_error_exits_32(self) -> None:
        """A bad flag value is a usage error."""
        with tempfile.TemporaryDirectory() as directory:
            code, _, _ = run(directory, "CMakeLists.txt", CLEAN, "--spaces=x")
        assert code == USAGE_ERROR_EXIT_CODE

    def test_non_ascii_utf8_file(self) -> None:
        """A UTF-8 file with non-ASCII comments is read without a decode error."""
        with tempfile.TemporaryDirectory() as directory:
            code, out, _ = run(directory, "CMakeLists.txt", "# café ☃\n" + CLEAN)
        assert (code, out) == (0, "")


if __name__ == "__main__":
    unittest.main()
