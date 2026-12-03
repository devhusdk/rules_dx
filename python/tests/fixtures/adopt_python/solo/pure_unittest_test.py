# Copyright 2026 devhusdk
"""Stdlib unittest coverage for the manifest-free module."""

import math
import unittest

import pure


class CircleAreaTest(unittest.TestCase):
    """Circle area cases."""

    def test_zero(self) -> None:
        """A zero radius has zero area."""
        assert pure.circle_area(0.0) == 0.0

    def test_scales_with_square(self) -> None:
        """Doubling the radius quadruples the area."""
        assert math.isclose(pure.circle_area(2.0), 4.0 * pure.circle_area(1.0))


if __name__ == "__main__":
    unittest.main()
