# Copyright 2026 devhusdk
"""PyPI publishing probe package."""

import sys


def main() -> None:
    """Report that the probe package is installed."""
    sys.stdout.write("dx-pypi-probe ok\n")
