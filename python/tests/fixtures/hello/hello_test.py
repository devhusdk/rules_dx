# Copyright 2026 devhusdk
"""Proves wrapper test, imports, and coverage."""

from hello import greet


def test_greet() -> None:
    """Greet the world."""
    assert greet("world") == "Hello, world!"
