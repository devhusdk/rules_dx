"""Tests for the polyglot geometry helpers."""

from rectangles import area


def test_area() -> None:
    """Area multiplies width by height."""
    assert area(3, 4) == 12
