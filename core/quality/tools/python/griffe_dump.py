"""Loads one Python package statically with griffe and dumps its API as JSON."""

import argparse
import ast
import json
import logging
import os
import pathlib
import platform
import shutil
import sys
import tokenize
from collections.abc import Iterable, Sequence
from dataclasses import dataclass
from typing import override

sys.path.insert(0, str(pathlib.Path(__file__).absolute().parent))

from tool_bootstrap import Dynamic, import_module

PYTHON_SUFFIXES = (".py", ".pyi")
FORMAT = 1
DOCSTYLES = ("google", "numpy", "sphinx")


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


class _FailOnError(logging.Handler):
    """Remembers every record at ERROR or above."""

    def __init__(self) -> None:
        super().__init__(level=logging.ERROR)
        self.errors: list[str] = []

    @override
    def emit(self, record: logging.LogRecord) -> None:
        """Store the formatted message."""
        self.errors.append(record.getMessage())


def _encoder() -> Dynamic:
    """Return a JSON encoder that writes every griffe expression as source text."""
    base = import_module("griffe").JSONEncoder
    expression = import_module("griffe").Expr

    class Encoder(base):
        """Renders expressions as strings so the mapper never parses their tree."""

        @override
        def default(self, o: object) -> object:
            """Encode one object."""
            if isinstance(o, (expression, SourcePath)):
                return str(o)
            return super().default(o)

    return Encoder


def _parse(argv: Sequence[str]) -> argparse.Namespace:
    """Parse the command line."""
    parser = argparse.ArgumentParser(prog="griffe_dump")
    parser.add_argument("--root", required=True)
    parser.add_argument("--package", required=True)
    parser.add_argument("--docstyle", required=True, choices=DOCSTYLES)
    parser.add_argument("--out", required=True)
    parser.add_argument("--sources")
    parser.add_argument("--imports")
    parser.add_argument("--workspace")
    parser.add_argument("--label")
    parser.add_argument("--library")
    parser.add_argument("--manifest")
    return parser.parse_args(argv)


class StageError(Exception):
    """A staging failure whose message is printed as is."""


def _lines(path: str) -> list[str]:
    """Return the non-empty lines of one multiline params file."""
    text = pathlib.Path(path).read_text(encoding="utf-8")
    return [line for line in text.splitlines() if line]


def _rlocation_path(workspace: str, short_path: str) -> str:
    """Return one file's path below the runfiles root."""
    if short_path.startswith("../"):
        return short_path[3:]
    return f"{workspace}/{short_path}"


def _repo_relative_path(short_path: str) -> str:
    """Return a File.short_path relative to the root of its own repository."""
    if short_path.startswith("../"):
        rest = short_path[3:]
        slash = rest.find("/")
        return rest[slash + 1 :] if slash >= 0 else ""
    return short_path


@dataclass(frozen=True)
class StageTarget:
    """The package a staging run copies and where it copies it."""

    workspace: str
    package: str
    root: str
    label: str
    library: str


def stage(
    rows: Iterable[Sequence[str]], imports: Iterable[str], target: StageTarget
) -> list[str]:
    """Copy the package sources under the root and return the sorted srcs lines.

    Parameters
    ----------
    rows : Iterable[Sequence[str]]
        One (path, short_path, generated) row per candidate file.
    imports : Iterable[str]
        Import roots below the runfiles root.
    target : StageTarget
        Package, destination and diagnostics labels.

    Returns
    -------
    list[str]
        The sorted manifest lines.

    Raises
    ------
    StageError
        If two files stage as one path or the library has no source for the package.

    """
    workspace, package, root = target.workspace, target.package, target.root
    ordered = sorted(imports, key=lambda imp: -len(imp))
    originals: dict[str, str] = {}
    lines: list[str] = []
    for path, short_path, generated in rows:
        if not short_path.endswith((".py", ".pyi")):
            continue
        location = _rlocation_path(workspace, short_path)
        rel = next(
            (
                location[len(imp) + 1 :]
                for imp in ordered
                if location.startswith(imp + "/")
            ),
            _repo_relative_path(short_path),
        )
        if not (
            rel.startswith(package + "/") or rel in (package + ".py", package + ".pyi")
        ):
            continue
        if rel in originals:
            msg = (
                f"docs of {target.label}: "
                f"{originals[rel]} and {path} both stage as {rel}"
            )
            raise StageError(msg)
        originals[rel] = path
        lines.append(f"{rel}\t{_repo_relative_path(short_path)}\t{generated}\n")
    if not originals:
        msg = (
            f"docs of {target.label}: library {target.library} "
            f"has no Python source for package '{package}'"
        )
        raise StageError(msg)
    for rel, path in originals.items():
        destination = pathlib.Path(root, rel)
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, destination)
    return sorted(lines)


def _version() -> str:
    """Return the installed griffelib version, or "unknown" without metadata."""
    metadata = import_module("importlib.metadata").version
    return str(metadata("griffelib") or "unknown")


def _check_sources(root: str, package: str) -> None:
    """Parse every source of the package without running it."""
    base = pathlib.Path(root)
    paths = [base / package]
    paths += [base / f"{package}{suffix}" for suffix in (".py", ".pyi")]
    for path in paths:
        files = sorted(path.rglob("*")) if path.is_dir() else [path]
        for file in files:
            if not file.is_file():
                continue
            if file.suffix in (".so", ".pyd"):
                msg = f"compiled module {file.relative_to(base)} is not supported"
                raise RuntimeError(msg)
            if file.suffix in PYTHON_SUFFIXES:
                try:
                    ast.parse(SourcePath(file).read_text(), str(file))
                except (SyntaxError, ValueError) as error:
                    msg = f"{file.relative_to(base)}: {error}"
                    raise RuntimeError(msg) from error


def _load(root: str, package: str, docstyle: str) -> Dynamic:
    """Load one package statically and return its griffe module.

    Parameters
    ----------
    root : str
        Directory holding the package sources.
    package : str
        Package name.
    docstyle : str
        Docstring parser name.

    Returns
    -------
    Dynamic
        The loaded griffe module.

    Raises
    ------
    RuntimeError
        If griffe fails or logs an error.

    """
    loader_class = import_module("griffe").GriffeLoader
    griffe_error = import_module("griffe").GriffeError
    import_module("griffe._internal.finder").Path = SourcePath
    handler = _FailOnError()
    logger = logging.getLogger("griffe")
    logger.addHandler(handler)
    try:
        loader = loader_class(
            search_paths=[root],
            allow_inspection=False,
            docstring_parser=docstyle,
        )
        module = loader.load(package, try_relative_path=False)
        loader.resolve_aliases(implicit=False, external=False)
    except griffe_error as error:
        raise RuntimeError(str(error)) from error
    finally:
        logger.removeHandler(handler)
    if handler.errors:
        raise RuntimeError("; ".join(handler.errors))
    return module


def dump(root: str, package: str, docstyle: str) -> str:
    """Return the JSON text of one package, or raise on any failure.

    Parameters
    ----------
    root : str
        Directory holding the package sources.
    package : str
        Package name.
    docstyle : str
        Docstring parser name.

    Returns
    -------
    str
        The JSON document.

    Raises
    ------
    RuntimeError
        If the package cannot be loaded or is not a source package under root.

    """
    _check_sources(root, package)
    module = _load(root, package, docstyle)
    path = module.filepath
    if not isinstance(path, pathlib.Path) or not _is_under(path, pathlib.Path(root)):
        msg = f"package '{package}' is not a source package under the root"
        raise RuntimeError(msg)
    document = {
        "format": FORMAT,
        "package": package,
        "docstyle": docstyle,
        "griffe": _version(),
        "python": platform.python_version(),
        "module": module,
    }
    text = json.dumps(document, cls=_encoder(), full=True, sort_keys=True)
    return json.dumps(_relativize(json.loads(text), _prefixes(root)), sort_keys=True)


def _prefixes(root: str) -> tuple[str, ...]:
    """Return the absolute and the working-directory-relative spelling of the root."""
    absolute = pathlib.Path(root).absolute()
    spellings = [absolute]
    if absolute.is_relative_to(pathlib.Path.cwd()):
        spellings.append(absolute.relative_to(pathlib.Path.cwd()))
    return tuple(f"{path}{os.sep}" for path in spellings)


def _relativize(value: object, prefixes: tuple[str, ...]) -> object:
    """Return value with every path under one of the prefixes made relative and POSIX."""
    if isinstance(value, str):
        for prefix in prefixes:
            if value.startswith(prefix):
                return pathlib.PurePath(value.removeprefix(prefix)).as_posix()
        return value
    if isinstance(value, list):
        return [_relativize(item, prefixes) for item in value]
    if isinstance(value, dict):
        return {key: _relativize(item, prefixes) for key, item in value.items()}
    return value


def _is_under(path: pathlib.Path, root: pathlib.Path) -> bool:
    """Compare lexically, as staged inputs are symlinks that must not be followed."""
    lexical = pathlib.PurePath(os.path.normpath(path.absolute()))
    roots = {os.path.normpath(root.absolute()), str(root.resolve())}
    return any(lexical.is_relative_to(pathlib.PurePath(r)) for r in roots)


def _remove_tree(path: pathlib.Path) -> None:
    """Remove a directory tree that may be absent."""
    if path.exists():
        shutil.rmtree(path)


def _stage_sources(args: argparse.Namespace) -> None:
    """Stage the listed sources under the root and write their manifest."""
    rows = [line.split("\t") for line in _lines(args.sources)]
    target = StageTarget(
        args.workspace, args.package, args.root, args.label, args.library
    )
    lines = stage(rows, _lines(args.imports), target)
    pathlib.Path(args.manifest).write_text("".join(lines), encoding="utf-8")


def _write_dump(args: argparse.Namespace) -> int:
    """Write the dump of the package under the root and return the exit code."""
    try:
        text = dump(args.root, args.package, args.docstyle)
    except (
        RuntimeError,
        OSError,
        ValueError,
        TypeError,
        LookupError,
        ImportError,
    ) as error:
        sys.stderr.write(f"griffe_dump: {error}\n")
        return 1
    pathlib.Path(args.out).write_text(text, encoding="utf-8")
    return 0


def main(argv: Sequence[str]) -> int:
    """Run the dump and return the exit code.

    Parameters
    ----------
    argv : Sequence[str]
        Command line without the program name.

    Returns
    -------
    int
        0 on success, 1 on any failure.

    """
    args = _parse(argv)
    if not args.sources:
        return _write_dump(args)
    root = pathlib.Path(args.root)
    _remove_tree(root)
    try:
        _stage_sources(args)
        return _write_dump(args)
    except StageError as error:
        sys.stderr.write(f"{error}\n")
        return 1
    finally:
        _remove_tree(root)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
