"""Prints the runfile named by the first argument."""

import sys
from pathlib import Path

from python.runfiles import Runfiles

if __name__ == "__main__":
    runfiles = Runfiles.Create()
    if runfiles is None:
        sys.exit("runfiles_main: no runfiles directory or manifest")
    path = runfiles.Rlocation(sys.argv[1])
    if path is None:
        sys.exit(f"runfiles_main: no runfile {sys.argv[1]}")
    sys.stdout.buffer.write(Path(path).read_bytes())
