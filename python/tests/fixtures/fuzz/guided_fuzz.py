"""Atheris fuzz target whose planted crash needs coverage feedback to reach."""

import sys

import atheris


def one_input(data: bytes) -> None:
    """Raise on the planted crashing input, one byte comparison at a time.

    Parameters
    ----------
    data : bytes
        The fuzzer-provided input.

    Raises
    ------
    ValueError
        If the input starts with the planted word.

    """
    if len(data) <= len(b"FUZZ"):
        return
    if data[0] != ord("F"):
        return
    if data[1] != ord("U"):
        return
    if data[2] != ord("Z"):
        return
    if data[3] != ord("Z"):
        return
    msg = "planted crash"
    raise ValueError(msg)


if __name__ == "__main__":
    atheris.Setup(sys.argv, one_input)
    atheris.Fuzz()
