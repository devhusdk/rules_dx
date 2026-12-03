# Copyright 2026 devhusdk
"""Module entry point for the native probe."""

import sys

from dx_native_probe import greet

sys.stdout.write(f"{greet()}\n")
