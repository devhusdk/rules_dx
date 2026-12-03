# Copyright 2026 devhusdk
"""Prints the runfile named by the first argument."""

import sys
from pathlib import Path

from python.runfiles import Runfiles  # ty: ignore[import-not-found]

if __name__ == "__main__":
    sys.stdout.buffer.write(Path(Runfiles.Create().Rlocation(sys.argv[1])).read_bytes())
