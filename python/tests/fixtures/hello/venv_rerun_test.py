# Copyright 2026 devhusdk
"""Checks that a re-run child interpreter is the venv interpreter."""

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

CHILD = (
    "import json, sys, hello; "
    "print(json.dumps({'prefix': sys.prefix, 'executable': sys.executable, "
    "'greeting': hello.greet('x')}))"
)


def norm(path: str | Path) -> str:
    """Return the case-normalized real path."""
    return os.path.normcase(Path(path).resolve())


class VenvRerunTest(unittest.TestCase):
    """Venv re-run cases."""

    def test_child_interpreter_is_the_venv(self) -> None:
        """The child interpreter runs inside the venv."""
        with tempfile.TemporaryDirectory() as cwd:
            result = subprocess.run(
                [sys.executable, "-c", CHILD],
                cwd=cwd,
                env=os.environ.copy(),
                capture_output=True,
                text=True,
                check=False,
            )
        assert result.returncode == 0, result.stderr
        child = json.loads(result.stdout.strip().splitlines()[-1])
        assert norm(child["prefix"]) == norm(sys.prefix)
        assert (Path(child["prefix"]) / "pyvenv.cfg").exists()
        assert child["greeting"] == "Hello, x!"


if __name__ == "__main__":
    unittest.main()
