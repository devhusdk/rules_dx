# Copyright 2026 devhusdk
"""cmakelint entry point."""

import importlib
import os
import pathlib
import sys
from typing import IO, Any

sys.path.insert(0, str(pathlib.Path(__file__).absolute().parent))

from tool_bootstrap import import_tool


def utf8_open(
    filename: str | os.PathLike[str],
    mode: str = "r",
    buffering: int = -1,
    newline: str | None = None,
) -> IO[Any]:
    """Open text files as strict UTF-8; binary modes pass through.

    Parameters
    ----------
    filename : str | os.PathLike[str]
        File to open.
    mode : str
        Open mode; binary modes keep their bytes unchanged.
    buffering : int
        Buffering policy, as for `open`.
    newline : str | None
        Newline translation for text modes, as for `open`.

    Returns
    -------
    IO[Any]
        The opened stream.

    """
    path = pathlib.Path(filename)
    if "b" in mode:
        return path.open(mode, buffering)
    return path.open(
        mode, buffering, encoding="utf-8", errors="strict", newline=newline
    )


def main() -> int:
    """Run cmakelint with UTF-8 file reads."""
    for stream in (sys.stdout, sys.stderr):
        reconfigure = getattr(stream, "reconfigure", None)
        if reconfigure is not None:
            reconfigure(encoding="utf-8")
    tool = import_tool("cmakelint.main", "main")
    importlib.import_module("cmakelint.main").__dict__.update(open=utf8_open)
    return int(tool())


if __name__ == "__main__":
    sys.exit(main())
