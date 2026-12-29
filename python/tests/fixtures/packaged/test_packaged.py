"""A python_binary runs when py_pex_binary and py_image_layer package it."""

import os
import subprocess
import sys
import tarfile
import unittest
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
    if sys.platform == "win32":
        return {"SYSTEMROOT": os.environ["SYSTEMROOT"], "PATH": ""}
    return {}


def output(command: list[str]) -> str:
    """Return what the command prints outside the runfiles."""
    return subprocess.run(
        command,
        check=True,
        capture_output=True,
        cwd=os.environ["TEST_TMPDIR"],
        env=clean_env(),
        text=True,
    ).stdout


class PackagedTest(unittest.TestCase):
    """Runs what each packaging rule builds from one python_binary."""

    def test_pex_runs(self) -> None:
        """The pex holds the entrypoint, the library and the wheel."""
        (pex,) = located("PEX")
        self.assertEqual(output([sys.executable, str(pex)]), EXPECTED)

    def test_image_layers_run(self) -> None:
        """The layers unpacked over one root hold the whole application."""
        root = Path(os.environ["TEST_TMPDIR"]) / "image"
        for layer in located("LAYERS"):
            with tarfile.open(layer) as archive:
                archive.extractall(root, filter="tar")
        (launcher,) = [path for path in root.iterdir() if path.is_file()]
        self.assertEqual(output([str(launcher)]), EXPECTED)


if __name__ == "__main__":
    unittest.main()
