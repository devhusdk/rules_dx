# Copyright 2026 devhusdk
"""Tests for the polyglot geometry helpers."""

from rectangles import area

RECTANGLE_AREA = 12


def test_area() -> None:
    """Area multiplies width by height."""
    assert area(3, 4) == RECTANGLE_AREA
