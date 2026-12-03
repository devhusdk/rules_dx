# Copyright 2026 devhusdk
"""Native extension probe package."""

import os
from pathlib import Path

if hasattr(os, "add_dll_directory"):
    os.add_dll_directory(str(Path(__file__).resolve().parent))

from ._core import greet

__all__ = ["greet"]
