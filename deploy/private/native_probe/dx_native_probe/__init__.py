"""Native extension probe package."""

import importlib
import os
from pathlib import Path

if hasattr(os, "add_dll_directory"):
    os.add_dll_directory(str(Path(__file__).resolve().parent))

greet = importlib.import_module("._core", __name__).greet

__all__ = ["greet"]
