# Copyright 2026 devhusdk
"""docstrfmt entry point."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).absolute().parent))

from tool_bootstrap import import_tool

if __name__ == "__main__":
    sys.exit(import_tool("docstrfmt.main", "main")())
