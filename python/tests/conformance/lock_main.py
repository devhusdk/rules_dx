# Copyright 2026 devhusdk
"""Prints a greeting after importing a locked package."""

import sys

import pytest

if __name__ == "__main__":
    if pytest.__name__ != "pytest":
        msg = "unexpected pytest module name"
        raise RuntimeError(msg)
    sys.stdout.write("hello lock\n")
