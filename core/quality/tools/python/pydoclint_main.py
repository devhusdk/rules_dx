"""Run the pinned pydoclint entry point with exit-code propagation."""

import sys
import warnings
from pathlib import Path

sys.path.insert(0, str(Path(__file__).absolute().parent))

from tool_bootstrap import import_module

NO_PATH = r"(?!)"


def main() -> None:
    """Run pydoclint without its built-in exclude, which skips paths such as `.github/`."""
    warnings.filterwarnings("ignore", category=SyntaxWarning)
    import_module("pydoclint.main").main(default_map={"exclude": NO_PATH})


if __name__ == "__main__":
    main()
