"""Runs `griffe check <package> --against <ref> --search <dir>` on pinned griffe."""

import argparse
import ast
import contextlib
import importlib
import pathlib
import sys
import tokenize
from collections.abc import Sequence
from typing import NamedTuple, override

sys.path.insert(0, str(pathlib.Path(__file__).absolute().parent))

from tool_bootstrap import Dynamic, import_tool

PYTHON_SUFFIXES = (".py", ".pyi")
UNCHECKED = "could not check "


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


class SourcePath(pathlib.Path):
    """Path whose Python source is decoded the way Python decodes it.

    griffe reads every source as UTF-8 and drops a module that declares another
    encoding.
    """

    @override
    def read_text(
        self,
        encoding: str | None = None,
        errors: str | None = None,
        newline: str | None = None,
    ) -> str:
        """Return the text, by the declared encoding if this is a Python source."""
        if self.suffix not in PYTHON_SUFFIXES:
            return super().read_text(encoding=encoding, errors=errors)
        with tokenize.open(str(self)) as source:
            return source.read()


class Source(NamedTuple):
    """Source file of one importable module.

    `error` says why griffe cannot read it, or is empty.
    """

    module: str
    content: bytes
    error: str


def _parse_error(module: str, path: pathlib.Path) -> str:
    """Return where and why the source of a module does not parse, or an empty string."""
    try:
        ast.parse(SourcePath(path).read_text(), str(path))
    except SyntaxError as error:
        return f"{module}, line {error.lineno or 1}: {error.msg}"
    except ValueError as error:
        return f"{module}: {error}"
    return ""


def _source_recorder(sources: dict[str, Source]) -> Dynamic:
    """Return a griffe extension that records the source of every importable module.

    Parameters
    ----------
    sources : dict[str, Source]
        Receives the sources, by module name and file suffix.

    Returns
    -------
    Dynamic
        The extension, to pass to one griffe load.

    """
    base = import_tool("griffe", "Extension")

    class Recorder(base):
        """Reads the sources while a git baseline is still checked out."""

        @override
        def on_package(
            self, *, pkg: Dynamic, loader: Dynamic, **_kwargs: object
        ) -> None:
            """Record the modules. One below an unreadable package is unreadable too."""
            unread: dict[tuple[str, ...], str] = {}
            for parts, path in loader.finder.submodules(pkg):
                folders = path.parents[: len(parts) - 1]
                if path.suffix not in PYTHON_SUFFIXES or not all(
                    any(folder.glob("__init__.py*")) for folder in folders
                ):
                    continue
                name = ".".join((pkg.path, *parts))
                error = unread.get(parts[:-1], "") or _parse_error(name, path)
                if error:
                    unread[parts] = error
                sources[name + path.suffix] = Source(name, path.read_bytes(), error)

    return import_tool("griffe", "load_extensions")(Recorder())


def _follow(package: Dynamic, path: str, found: set[str]) -> None:
    """Add a path and every path that its import or its base classes lead to.

    Parameters
    ----------
    package : Dynamic
        Loaded package.
    path : str
        Full name of an object, which may be missing from the package.
    found : set[str]
        Receives the paths.

    """
    if path in found:
        return
    found.add(path)
    with contextlib.suppress(KeyError, import_tool("griffe", "AliasResolutionError")):
        target = package.modules_collection[path]
        if target.is_alias:
            _follow(package, target.target_path, found)
        elif target.is_class:
            _follow_bases(package, target, found)


def _follow_bases(package: Dynamic, parent: Dynamic, found: set[str]) -> None:
    """Follow the base classes of one class."""
    for base in parent.bases:
        _follow(package, str(getattr(base, "canonical_path", base)), found)


def _public_imports(package: Dynamic) -> set[str]:
    """Return the paths that the public names of a package are defined under.

    These are the targets of public imports and the bases of public classes.

    Parameters
    ----------
    package : Dynamic
        Loaded package.

    Returns
    -------
    set[str]
        Every path on the way from a public name to its definition.

    """
    found: set[str] = set()
    pending = [package]
    while pending:
        parent = pending.pop()
        if parent.is_class:
            _follow_bases(package, parent, found)
        for member in parent.members.values():
            if member.is_alias:
                if member.is_public or (member.wildcard and parent.exports):
                    _follow(package, member.target_path, found)
            elif member.is_public and (member.is_module or member.is_class):
                pending.append(member)
    return found


def _is_public(package: Dynamic, module: str, imports: set[str]) -> bool:
    """Tell whether a module is part of the public API by griffe's own rules.

    Parameters
    ----------
    package : Dynamic
        Loaded package.
    module : str
        Full name of a module that griffe may have left out.
    imports : set[str]
        Result of _public_imports for the package.

    Returns
    -------
    bool
        True if every part of the name is public, or if a public name of the
        package comes from the module.

    """
    if any(f"{path}.".startswith(f"{module}.") for path in imports) or any(
        module.startswith(f"{path}.") for path in imports
    ):
        return True
    make_module = import_tool("griffe", "Module")
    parent = package
    for part in module.split(".")[1:]:
        member = parent.members.get(part)
        if member is None or member.is_alias:
            member = make_module(part, parent=parent)
        if not member.is_public:
            return False
        parent = member
    return True


def _unchecked(module: str, error: str) -> str:
    """Return the report line of a module that griffe cannot compare."""
    version = f"{sys.version_info.major}.{sys.version_info.minor}"
    return (
        f"{UNCHECKED}{module}: Python {version} cannot read {error}. Compare its "
        'public names by hand, then deploy with api_compat = "warn".'
    )


def breaking_lines(
    package: str,
    against: str | None,
    search: Sequence[str],
    old_search: Sequence[str] | None = None,
) -> list[str]:
    """Return one line per breaking change and per module that cannot be compared.

    griffe leaves out a module that it cannot read, so its changes would go
    unseen, or reports it as removed. A public one is listed as not checked,
    unless it has the same source on both sides.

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
        A change starts with its file and line, the other lines with UNCHECKED.

    """
    load = import_tool("griffe", "load")
    find = import_tool("griffe", "find_breaking_changes")
    finder: Dynamic = importlib.import_module("griffe._internal.finder")
    finder.Path = SourcePath
    old_sources: dict[str, Source] = {}
    new_sources: dict[str, Source] = {}
    recorder = _source_recorder(old_sources)
    try:
        if old_search is not None and len(old_search) > 0:
            old = load(package, search_paths=old_search, extensions=recorder)
        else:
            old = import_tool("griffe", "load_git")(
                package, ref=against, search_paths=search, extensions=recorder
            )
        new = load(
            package, search_paths=search, extensions=_source_recorder(new_sources)
        )
    except import_tool("griffe", "LoadingError") as error:
        return [_unchecked(package, f"its __init__.py: {error}")]
    lines = []
    unchecked = set()
    imports = _public_imports(old)
    for key, source in old_sources.items():
        current = new_sources.get(key)
        if (
            not (source.error or (current and current.error))
            or (current and current.content == source.content)
            or not _is_public(old, source.module, imports)
        ):
            continue
        if current:
            unchecked.add(source.module)
            lines.append(
                _unchecked(
                    source.module,
                    f"the earlier {source.error}"
                    if source.error
                    else f"the new {current.error}",
                )
            )
        else:
            lines.append(f"{key}:1: {source.module}: Public object was removed")
    for change in find(old, new):
        origin = f"{change.obj.canonical_path}."
        if any(origin.startswith(f"{module}.") for module in unchecked):
            continue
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
