# Copyright 2026 devhusdk
"""rst2html entry point for Vale's reStructuredText conversion."""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).absolute().parent))

from tool_bootstrap import import_tool


def main() -> None:
    """Run docutils' HTML publisher over the command line arguments."""
    publish_cmdline = import_tool("docutils.core", "publish_cmdline")
    publish_cmdline(writer="html", description="Converts reStructuredText to HTML.")


if __name__ == "__main__":
    main()
