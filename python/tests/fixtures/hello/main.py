# Copyright 2026 devhusdk
"""Thin wrapper over the hello library."""

import sys

from hello import greet


def main() -> None:
    """Print the greeting."""
    sys.stdout.write(greet("world") + "\n")


if __name__ == "__main__":
    main()
