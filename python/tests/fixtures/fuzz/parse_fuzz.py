"""Atheris fuzz target that crashes on inputs starting with a bang."""

import sys

import atheris


def one_input(data: bytes) -> None:
    """Raise on the planted crashing input.

    Parameters
    ----------
    data : bytes
        The fuzzer-provided input.

    Raises
    ------
    ValueError
        If the input starts with a bang.

    """
    if data.startswith(b"!"):
        msg = "planted crash"
        raise ValueError(msg)


if __name__ == "__main__":
    atheris.Setup(sys.argv, one_input)
    atheris.Fuzz()
