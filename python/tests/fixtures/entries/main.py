# Copyright 2026 devhusdk
"""Thin entry library owning main.py."""

import sys

import helper


def message() -> str:
    """Return the entry message."""
    return "entry " + helper.suffix("x")


if __name__ == "__main__":
    sys.stdout.write(message() + "\n")
