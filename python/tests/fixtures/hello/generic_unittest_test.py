# Copyright 2026 devhusdk
"""Stdlib unittest fixture for the generic Python test route."""

import unittest

from hello import greet


class GreetTest(unittest.TestCase):
    """Greeting cases."""

    def test_greet(self) -> None:
        """Greet the world."""
        assert greet("world") == "Hello, world!"


if __name__ == "__main__":
    unittest.main()
