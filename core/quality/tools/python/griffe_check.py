"""Runs `griffe check <package> --against <ref> --search <dir>` on pinned griffe."""

import argparse
import ast
import pathlib
import sys
from collections.abc import Sequence
from typing import override

sys.path.insert(0, str(pathlib.Path(__file__).absolute().parent))

from tool_bootstrap import Dynamic, import_tool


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


def _parse_error(path: pathlib.Path) -> tuple[int, str] | None:
    """Return the line and text of the error that stops a source from parsing."""
    try:
        ast.parse(path.read_text(encoding="utf-8"), str(path))
    except SyntaxError as error:
        return error.lineno or 0, error.msg
    except ValueError as error:
        return 0, str(error)
    return None


def _unparsed_recorder(unparsed: dict[str, tuple[bytes, str]]) -> Dynamic:
    """Return a griffe extension that records the modules griffe drops as unparsable.

    Parameters
    ----------
    unparsed : dict[str, tuple[bytes, str]]
        Receives the source and the report line of each module, by module file.

    Returns
    -------
    Dynamic
        The extension, to pass to one griffe load.

    """
    base = import_tool("griffe", "Extension")

    class Recorder(base):
        """Checks the sources while a git baseline is still checked out."""

        @override
        def on_package(
            self, *, pkg: Dynamic, loader: Dynamic, **_kwargs: object
        ) -> None:
            """Record every importable module that does not parse."""
            for parts, path in loader.finder.submodules(pkg):
                folders = path.parents[: len(parts) - 1]
                if path.suffix not in (".py", ".pyi") or not all(
                    any(folder.glob("__init__.py*")) for folder in folders
                ):
                    continue
                error = _parse_error(path)
                if error is not None:
                    line, message = error
                    name = ".".join((pkg.path, *parts))
                    unparsed[name + path.suffix] = (
                        path.read_bytes(),
                        f"{path}:{line}: {name}: Module cannot be compared: {message}",
                    )

    return import_tool("griffe", "load_extensions")(Recorder())


def breaking_lines(
    package: str,
    against: str | None,
    search: Sequence[str],
    old_search: Sequence[str] | None = None,
) -> list[str]:
    """Return one line per breaking change between the old API and the new one.

    griffe leaves out a module that does not parse, so its changes would go
    unseen. An old one is reported unless the new package has the same source.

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
    old_unparsed: dict[str, tuple[bytes, str]] = {}
    new_unparsed: dict[str, tuple[bytes, str]] = {}
    recorder = _unparsed_recorder(old_unparsed)
    if old_search is not None and len(old_search) > 0:
        old = load(package, search_paths=old_search, extensions=recorder)
    else:
        old = import_tool("griffe", "load_git")(
            package, ref=against, search_paths=search, extensions=recorder
        )
    new = load(
        package, search_paths=search, extensions=_unparsed_recorder(new_unparsed)
    )
    lines = [
        line
        for module, (source, line) in old_unparsed.items()
        if module not in new_unparsed or new_unparsed[module][0] != source
    ]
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
