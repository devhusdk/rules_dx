# Copyright 2026 devhusdk
"""Consumer test reading a greeting written by Go."""

import unittest
from pathlib import Path

from api.v1 import greeting_pb2

EXPECTED_TIMES = 3


class ConsumeTest(unittest.TestCase):
    """Check the Python proto bindings parse Go output."""

    def test_parses_what_go_wrote(self) -> None:
        """Parse the greeting.bin fixture."""
        path = Path(__file__).parent / "greeting.bin"
        greeting = greeting_pb2.Greeting.FromString(path.read_bytes())
        assert greeting.name == "from go"
        assert greeting.times == EXPECTED_TIMES


if __name__ == "__main__":
    unittest.main()
