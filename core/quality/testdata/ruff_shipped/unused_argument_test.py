"""Fixture whose test helper takes an argument it never reads."""


def check_total(first: int, second: int) -> int:
    """Return the first operand.

    Parameters
    ----------
    first : int
        First operand.
    second : int
        Second operand, never read.

    Returns
    -------
    int
        The first operand.

    """
    return first


TOTAL = check_total(1, 2)
