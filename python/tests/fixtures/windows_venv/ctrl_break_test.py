"""Checks that a binary finishes its cleanup after Ctrl-Break and that its exit code comes back."""

import signal
import subprocess
import sys
import threading
import unittest
from pathlib import Path

EXIT_CODE = 23
LIMIT_SECONDS = 20


class CtrlBreakTest(unittest.TestCase):
    """Ctrl-Break for each native launcher."""

    def check(self, *command: str | Path) -> None:
        """Start the command in its own process group and send that group Ctrl-Break."""
        with subprocess.Popen(
            [*command, str(EXIT_CODE)],
            creationflags=subprocess.CREATE_NEW_PROCESS_GROUP,
            stdout=subprocess.PIPE,
            text=True,
        ) as child:
            limit = threading.Timer(LIMIT_SECONDS, child.kill)
            limit.start()
            try:
                assert child.stdout is not None
                assert child.stdout.readline() == "ready\n", (
                    "the program did not get ready"
                )
                child.send_signal(signal.CTRL_BREAK_EVENT)
                output, _ = child.communicate()
            finally:
                limit.cancel()
                child.kill()
        result = (output, child.returncode)
        assert result == ("cleaned up", EXIT_CODE), result

    def test_binary(self) -> None:
        """The binary's own launcher waits for the cleanup."""
        self.check(Path(sys.argv[1]).absolute())

    def test_venv_python(self) -> None:
        """The venv's python.exe waits for the cleanup."""
        self.check(sys.executable, Path(sys.argv[2]).absolute())

    def test_js_binary(self) -> None:
        """The launcher of a js_binary, and the Node it starts first, wait for the cleanup."""
        self.check(Path(sys.argv[3]).absolute())


if __name__ == "__main__":
    unittest.main(argv=sys.argv[:1])
