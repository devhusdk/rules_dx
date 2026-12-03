# Copyright 2026 devhusdk
"""Generic unittest run of the built binary."""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

USAGE_ERROR_EXIT_CODE = 2
BINARY = Path(os.environ["LEDGER_BIN"]).resolve()


class BinaryTest(unittest.TestCase):
    """Binary behavior cases."""

    def run_binary(self, *args: str) -> subprocess.CompletedProcess[str]:
        """Run the built binary in a scratch directory."""
        with tempfile.TemporaryDirectory() as cwd:
            return subprocess.run(
                [BINARY, *args],
                cwd=cwd,
                capture_output=True,
                text=True,
                timeout=60,
                check=False,
            )

    def test_list_prints_every_item(self) -> None:
        """Listing prints every item."""
        result = self.run_binary("list")
        assert result.returncode == 0, result.stderr
        assert result.stdout.splitlines() == [
            "bolt-m6\tBolt M6\t45",
            "nut-m6\tNut M6\t20",
            "washer-m6\tWasher M6\t8",
        ]

    def test_unknown_command_fails_with_usage(self) -> None:
        """An unknown command fails with usage."""
        result = self.run_binary("frobnicate")
        assert result.returncode == USAGE_ERROR_EXIT_CODE
        assert "No such command" in result.stderr


if __name__ == "__main__":
    unittest.main()
