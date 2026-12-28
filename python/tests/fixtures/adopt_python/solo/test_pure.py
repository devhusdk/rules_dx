"""Tests for the manifest-free module."""

import math

import pure


def test_area() -> None:
    """The area of the unit circle is pi."""
    assert pure.circle_area(0.0) == 0.0
    assert pure.circle_area(1.0) == math.pi
