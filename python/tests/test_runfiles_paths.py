"""A path that follows the link of a source stays in the runfiles of the test."""

import multiprocessing
import os
import subprocess
import sys
from pathlib import Path

_HERE = Path(__file__).resolve().parent


def test_resolve_finds_only_declared_files() -> None:
    """Look beside this file for a data file and for one that is not in data."""
    assert (_HERE / "test_temp_dir.py").is_file()
    assert not (_HERE / "BUILD.bazel").exists()


def test_realpath_of_bytes_stays_in_the_runfiles() -> None:
    """Resolve a bytes path to the same file as the str path."""
    assert os.fsdecode(os.path.realpath(os.fsencode(__file__))) == str(
        Path(__file__).resolve()
    )


def test_interpreter_still_resolves_to_its_installation() -> None:
    """Follow the links of the interpreter out of the workspace of the test.

    In a virtual environment on Windows, sys.executable is a launcher in the workspace.
    """
    interpreter = (
        Path(sys.base_prefix, "python.exe")
        if sys.platform == "win32"
        else Path(sys.executable)
    )
    assert _HERE.parents[1] not in interpreter.resolve().parents


def test_child_python_stays_in_the_runfiles() -> None:
    """Resolve this file in a Python that the test starts."""
    code = "import pathlib, sys; print(pathlib.Path(sys.argv[1]).resolve())"
    child = subprocess.run(
        [sys.executable, "-c", code, __file__],
        capture_output=True,
        check=True,
        text=True,
    )
    assert Path(child.stdout.strip()).parent == _HERE


def test_another_process_can_call_realpath() -> None:
    """Send the function to a worker process, as a pool does."""
    with multiprocessing.get_context("spawn").Pool(1) as pool:
        (kept,) = pool.map(os.path.realpath, [__file__])
    assert Path(kept).parent == _HERE
