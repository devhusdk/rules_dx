"""Directory links for tests on hosts that may refuse symlinks."""

import importlib
import pathlib
import sys


def link_directory(link: pathlib.Path, target: pathlib.Path) -> None:
    """Link a directory; Windows falls back to a junction, which needs no privilege."""
    try:
        link.symlink_to(target, target_is_directory=True)
    except OSError:
        if sys.platform != "win32":
            raise
        importlib.import_module("_winapi").CreateJunction(str(target), str(link))
