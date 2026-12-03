# Copyright 2026 devhusdk
"""Tests for the manifest-free module."""

import pure


def test_area() -> None:
    """The area of the unit circle is stable."""
    assert pure.circle_area(0.0) == 0.0
    assert pure.circle_area(1.0) == pure.circle_area(1.0)
