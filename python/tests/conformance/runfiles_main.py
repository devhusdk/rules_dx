"""Prints the runfile named by the first argument."""

import sys
from pathlib import Path

from python.runfiles import Runfiles  # ty: ignore[import-not-found]

if __name__ == "__main__":
    path = Runfiles.Create().Rlocation(sys.argv[1])
    if path is None:
        sys.exit(f"runfiles_main: no runfile {sys.argv[1]}")
    sys.stdout.buffer.write(Path(path).read_bytes())
