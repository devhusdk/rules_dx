# Copyright 2026 devhusdk
"""Custom-main fixture for the generic Python test route."""

import os
import sys

from hello import greet


def main() -> None:
    """Check the greeting and the fixture environment."""
    assert greet("world") == "Hello, world!"
    assert os.environ.get("DX_GENERIC_FIXTURE") == "1"
    sys.stdout.write("generic main ok\n")


if __name__ == "__main__":
    main()
