"""Fixture whose docstring omits a parameter."""


def add(first: int, second: int) -> int:
    """Add two integers.

    Parameters
    ----------
    first : int
        First operand.

    Returns
    -------
    int
        The sum.

    """
    return first + second


TOTAL = add(1, 2)
