# Copyright 2026 devhusdk
"""Run the pinned pydoclint entry point with exit-code propagation."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).absolute().parent))

from tool_bootstrap import import_tool

sys.exit(import_tool("pydoclint.main", "main")())
