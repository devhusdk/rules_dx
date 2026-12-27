"""sqlfluff entry point."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).absolute().parent))

from tool_bootstrap import import_module

if __name__ == "__main__":
    sys.exit(import_module("sqlfluff.cli.commands").cli())
