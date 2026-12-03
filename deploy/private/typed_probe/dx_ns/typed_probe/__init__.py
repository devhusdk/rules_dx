# Copyright 2026 devhusdk
"""Typed namespace-package probe."""

import importlib.resources
import sys


def main() -> None:
    """Exit non-zero when the packaged greeting data file is missing."""
    data = importlib.resources.files(__package__).joinpath("data", "greeting.txt")
    if not data.is_file():
        sys.stderr.write("dx-typed-probe: missing data/greeting.txt\n")
        sys.exit(1)
    sys.stdout.write(
        "dx-typed-probe " + data.read_text(encoding="utf-8").strip() + "\n"
    )
