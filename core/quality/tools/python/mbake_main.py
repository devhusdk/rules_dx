"""mbake entry point."""

import importlib
import os
import pathlib
import sys
from typing import IO, Any

sys.path.insert(0, str(pathlib.Path(__file__).absolute().parent))

from tool_bootstrap import import_module


def open_as_written(
    file: str | os.PathLike[str], mode: str = "r", *, encoding: str, newline: str = ""
) -> IO[Any]:
    """Open a text file without translating its line endings on any host."""
    return pathlib.Path(file).open(mode, encoding=encoding, newline=newline)


def main() -> None:
    """Run mbake, which would write CRLF line endings on Windows."""
    tool = import_module("mbake.cli").main
    importlib.import_module("mbake.core.formatter").__dict__.update(
        open=open_as_written
    )
    tool()


if __name__ == "__main__":
    main()
