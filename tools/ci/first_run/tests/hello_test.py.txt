"""Tests for the greeting helper."""

from greet.hello import greet


def test_greet() -> None:
    """Greet the world."""
    assert greet("world") == "Hello, world!"
