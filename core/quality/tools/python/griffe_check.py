# Copyright 2026 devhusdk
"""Runs `griffe check <package> --against <ref> --search <dir>` on pinned griffe."""

import argparse
import pathlib
import sys
from collections.abc import Sequence

sys.path.insert(0, str(pathlib.Path(__file__).absolute().parent))

from tool_bootstrap import import_tool


def parse(argv: Sequence[str]) -> argparse.Namespace:
    """Read the arguments the dry run passes to griffe check."""
    parser = argparse.ArgumentParser(prog="griffe_check")
    parser.add_argument("command", choices=["check"])
    parser.add_argument("package")
    old = parser.add_mutually_exclusive_group(required=True)
    old.add_argument("--against")
    old.add_argument("--old-search", action="append")
    parser.add_argument("--search", action="append", default=[])
    return parser.parse_args(argv)


def breaking_lines(
    package: str,
    against: str | None,
    search: Sequence[str],
    old_search: Sequence[str] | None = None,
) -> list[str]:
    """Return one line per breaking change between the old API and the new one.

    Parameters
    ----------
    package : str
        Package name.
    against : str | None
        Git ref of the old API, used when old_search is empty.
    search : Sequence[str]
        Search paths of the new API.
    old_search : Sequence[str] | None
        Search paths of an extracted old API.

    Returns
    -------
    list[str]
        One line per breaking change.

    """
    load = import_tool("griffe", "load")
    find = import_tool("griffe", "find_breaking_changes")
    if old_search is not None and len(old_search) > 0:
        old = load(package, search_paths=old_search)
    else:
        old = import_tool("griffe", "load_git")(
            package, ref=against, search_paths=search
        )
    new = load(package, search_paths=search)
    lines = []
    for change in find(old, new):
        path = change.obj.filepath
        lines.append(
            f"{path}:{change.obj.lineno or 0}: {change.obj.path}: {change.kind.value}"
        )
    return lines


def main(argv: Sequence[str]) -> int:
    """Print the breaking changes and return the exit code."""
    args = parse(argv)
    lines = breaking_lines(args.package, args.against, args.search, args.old_search)
    sys.stdout.writelines(f"{line}\n" for line in lines)
    return 1 if lines else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
