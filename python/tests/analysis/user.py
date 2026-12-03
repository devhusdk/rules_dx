# Copyright 2026 devhusdk
"""Analysis fixture that imports its dependency."""

import sys

import dep

sys.stdout.write(f"{dep.VALUE}\n")
