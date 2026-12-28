"""Checks that main_module runs a module as python -m does."""

import subprocess
import sys

ran = subprocess.run([sys.argv[1], "you"], capture_output=True, check=True, text=True)
if ran.stdout != "demo hello you\n":
    raise SystemExit(f"main_module printed {ran.stdout!r}")
