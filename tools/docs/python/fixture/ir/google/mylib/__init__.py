"""Shapes library."""

from enum import Enum

from mylib import _priv
from mylib._impl import Helper, area
from mylib.shapes import Circle

__all__ = ["area", "Shape", "Color", "Helper", "LIMIT", "Alias", "Circle"]

LIMIT: int = 10
"""Upper bound."""

type Alias = list[int]


class Color(Enum):
    """Colors."""

    RED = 1
    GREEN = 2


class Shape(Helper):
    """A shape.

    Args:
        name: The shape name.
    """

    scale: float = 1.0
    """Scale factor."""

    def __init__(self, name: str, *, sides: int = 0):
        self.name = name

    @property
    def label(self) -> str:
        """The label."""
        return self.name

    def grow(self, factor: float = 2.0) -> "Shape":
        """Grow it.

        Args:
            factor: The multiplier.

        Returns:
            The grown shape.

        Examples:
            >>> Shape("a").grow()
        """
        return self

    def _hidden(self):
        pass
