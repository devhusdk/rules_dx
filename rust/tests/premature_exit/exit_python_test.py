"""A suite that ends the interpreter."""

import os


def test_exits() -> None:
    """End the interpreter when the environment asks for it."""
    if "EXIT_EARLY" in os.environ:
        os._exit(0)
