"""Run what a packaging rule builds, away from the runfiles of the test."""

import os
import subprocess
import sys
from pathlib import Path

from python.runfiles import Runfiles

EXPECTED = "coverage greet\n"


def located(variable: str) -> list[Path]:
    """Return the runfiles paths the variable names."""
    runfiles = Runfiles.Create()
    if runfiles is None:
        raise FileNotFoundError("no runfiles directory or manifest")
    found: list[Path] = []
    for path in os.environ[variable].split():
        real = runfiles.Rlocation(path)
        if real is None:
            raise FileNotFoundError(path)
        found.append(Path(real))
    return found


def clean_env() -> dict[str, str]:
    """Return an environment that leads nowhere near the runfiles of this test."""
    cache = {"PEX_ROOT": os.environ["TEST_TMPDIR"]}
    if sys.platform == "win32":
        return cache | {"SYSTEMROOT": os.environ["SYSTEMROOT"], "PATH": ""}
    return cache


def output(command: list[str]) -> str:
    """Return what the command prints outside the runfiles."""
    run = subprocess.run(
        command,
        check=False,
        capture_output=True,
        cwd=os.environ["TEST_TMPDIR"],
        env=clean_env(),
        text=True,
    )
    sys.stderr.write(run.stderr)
    run.check_returncode()
    return run.stdout
