"""Native extension probe package."""

import importlib
import os
from pathlib import Path

if hasattr(os, "add_dll_directory"):
    os.add_dll_directory(str(Path(__file__).resolve().parent))

greet = importlib.import_module(".ext_core", __name__).greet

__all__ = ["greet"]
