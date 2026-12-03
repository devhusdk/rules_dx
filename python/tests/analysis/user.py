"""Analysis fixture that imports its dependency."""

import sys

import dep

sys.stdout.write(f"{dep.VALUE}\n")
