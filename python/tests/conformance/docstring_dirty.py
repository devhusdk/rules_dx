"""Lint fixture with an undocumented exception."""


def half(value: int) -> int:
    """Halve an even number.

    Parameters
    ----------
    value : int
        The number.

    Returns
    -------
    int
        The half.

    """
    if value % 2:
        raise ValueError(value)
    return value // 2
