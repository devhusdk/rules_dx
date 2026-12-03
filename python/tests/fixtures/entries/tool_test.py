# Copyright 2026 devhusdk
"""Generic test whose main comes from the target name."""

import unittest

import tool_util


class ToolTest(unittest.TestCase):
    """Tool helper cases."""

    def test_greeting(self) -> None:
        """The helper greets the world."""
        assert tool_util.greeting() == "hello world"


if __name__ == "__main__":
    unittest.main()
