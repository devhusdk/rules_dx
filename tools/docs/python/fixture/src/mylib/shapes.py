"""Shape helpers."""


def area(width: int, *, height: int = 1) -> int:
    """Computes an area.

    Args:
        width: The width.
        height: The height.

    Returns:
        The area.
    """
    return width * height


def _private() -> None:
    """Not public."""
