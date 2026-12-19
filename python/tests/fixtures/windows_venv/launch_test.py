"""Checks that a binary runs in its venv whatever runfiles environment it inherits."""

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


class LaunchTest(unittest.TestCase):
    """Ways to start a binary."""

    def check(self, **extra: str) -> None:
        """Start the binary and check every interpreter it reports."""
        env = {k: v for k, v in os.environ.items() if "RUNFILES" not in k.upper()}
        result = subprocess.run(
            [Path(sys.argv[1]).absolute()],
            cwd=tempfile.gettempdir(),
            env={**env, **extra},
            capture_output=True,
            text=True,
            check=False,
        )
        assert result.returncode == 0, result.stdout + result.stderr
        report = json.loads(result.stdout)
        assert report["prefix"] != report["base_prefix"]
        assert report["child"] == report["prefix"]
        assert report["worker"] == report["prefix"]

    def test_no_runfiles_environment(self) -> None:
        """A double click gives the binary no runfiles environment."""
        self.check()

    def test_environment_names_other_runfiles(self) -> None:
        """Another Bazel binary passes on its own runfiles environment."""
        self.check(RUNFILES_DIR=tempfile.gettempdir())


if __name__ == "__main__":
    unittest.main(argv=sys.argv[:1])
