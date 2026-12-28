"""Parses staged Fortran sources with FORD and dumps their public API as JSON."""

import argparse
import json
import os
import pathlib
import platform
import re
import sys
from collections.abc import Sequence

sys.path.insert(0, str(pathlib.Path(__file__).absolute().parent))

from tool_bootstrap import Dynamic, import_module

FORMAT = 1

_DECLARATIONS = {
    "module": r"^\s*module\s+{name}\b",
    "type": r"^\s*type\b(?!\s*\().*\b{name}\s*$",
    "function": r"\bfunction\s+{name}\b",
    "subroutine": r"\bsubroutine\s+{name}\b",
    "interface": r"^\s*(abstract\s+)?interface\s+{name}\b",
    "variable": r"^(?!\s*(public|private|protected|use|import)\b).*::.*\b{name}\b",
    "component": r"^(?!\s*(public|private|protected|use|import)\b).*::.*\b{name}\b",
    "binding": r"^\s*(procedure|generic|final)\b.*\b{name}\b",
}


def _parse(argv: Sequence[str]) -> argparse.Namespace:
    """Parse the command line."""
    parser = argparse.ArgumentParser(prog="ford_dump")
    parser.add_argument("--root", required=True)
    parser.add_argument("--out", required=True)
    return parser.parse_args(argv)


def _version() -> str:
    """Return the installed FORD version, or "unknown" without metadata."""
    metadata = import_module("importlib.metadata").version
    return str(metadata("FORD") or "unknown")


def _doc(entity: Dynamic) -> str:
    """Return the doc comment lines of one entity as Markdown text."""
    lines = [line.rstrip() for line in entity.doc_list]
    if lines and all(not line or line.startswith(" ") for line in lines):
        lines = [line.removeprefix(" ") for line in lines]
    return str("\n".join(lines).strip())


class _Dumper:
    """Collects the public entities of the parsed project."""

    def __init__(self, root: str) -> None:
        self.root = pathlib.Path(root)
        self.names = {
            str(path.resolve()): path.relative_to(self.root).as_posix()
            for path in self.root.rglob("*")
            if not path.is_dir()
        }
        self.sources: dict[str, list[str]] = {}
        self.objects: list[dict[str, Dynamic]] = []

    def _file(self, entity: Dynamic) -> str:
        """Return the root-relative path of the file declaring the entity."""
        source = entity.source_file
        path = pathlib.Path(source.path)
        if not path.is_absolute():
            path = pathlib.Path.cwd() / path
        real = str(path.resolve())
        if real in self.names:
            return self.names[real]
        try:
            return (
                pathlib.Path(os.path.normpath(path))
                .relative_to(self.root.absolute())
                .as_posix()
            )
        except ValueError as error:
            msg = f"{source.path} is not under the staged root"
            raise RuntimeError(msg) from error

    def _lines(self, file: str) -> list[str]:
        """Return the source lines of one staged file."""
        if file not in self.sources:
            text = (self.root / file).read_text(encoding="utf-8", errors="replace")
            self.sources[file] = text.splitlines()
        return self.sources[file]

    def _line(self, file: str, kind: str, name: str, start: int = 0) -> int:
        """Return the 1-based line of the first declaration of a name from a line on."""
        word = re.compile(
            _DECLARATIONS[kind].format(name=re.escape(name)), re.IGNORECASE
        )
        lines = self._lines(file)
        for index in range(max(start, 1) - 1, len(lines)):
            text = lines[index].split("!")[0]
            if word.search(text):
                return index + 1
        return max(start, 1)

    def _add(
        self,
        kind: str,
        path: str,
        entity: Dynamic,
        parent: str,
        signature: str,
        **extra: Dynamic,
    ) -> dict[str, Dynamic]:
        """Record one object."""
        file = self._file(entity)
        line = self._line(file, kind, entity.name, extra.pop("after", 0))
        record = {
            "kind": kind,
            "path": path,
            "name": entity.name,
            "parent": parent,
            "doc": _doc(entity),
            "signature": signature,
            "file": file,
            "line": line,
            "params": [],
            "returns": None,
            "extends": "",
        }
        record.update(extra)
        self.objects.append(record)
        return record

    def _arguments(self, procedure: Dynamic) -> list[dict[str, Dynamic]]:
        """Return the documented arguments of one procedure."""
        return [
            {
                "name": arg.name,
                "type": arg.full_type,
                "intent": arg.intent or "",
                "optional": bool(arg.optional),
                "doc": _doc(arg),
            }
            for arg in procedure.args
        ]

    def _procedure(self, procedure: Dynamic, module: str, parent: str) -> None:
        """Record one function, subroutine or abstract interface body."""
        is_function = procedure.proctype.lower() == "function"
        kind = "function" if is_function else "subroutine"
        path = f"{parent}.{procedure.name}"
        names = ", ".join(arg.name for arg in procedure.args)
        attributes = " ".join(str(attrib) for attrib in procedure.attribs)
        signature = f"{kind} {procedure.name}({names})"
        if attributes:
            signature = f"{attributes} {signature}"
        returns: dict[str, Dynamic] | None = None
        if is_function and procedure.retvar is not None:
            returns = {
                "type": procedure.retvar.full_type,
                "doc": _doc(procedure.retvar),
            }
            signature += f" result({procedure.retvar.name})"
        self._add(
            kind,
            path,
            procedure,
            parent,
            signature,
            params=self._arguments(procedure),
            returns=returns,
            module=module,
        )

    def _type(self, ftype: Dynamic, module: str) -> None:
        """Record one derived type with its public components and bindings."""
        path = f"{module}.{ftype.name}"
        extends = ""
        if ftype.extends is not None:
            extends = getattr(ftype.extends, "name", str(ftype.extends))
        attributes = ", ".join(str(attrib) for attrib in ftype.attribs)
        head = "type" + (f", {attributes}" if attributes else "")
        if extends:
            head += f", extends({extends})"
        record = self._add(
            "type",
            path,
            ftype,
            module,
            f"{head} :: {ftype.name}",
            extends=extends,
            module=module,
        )
        for variable in ftype.variables:
            if variable.permission != "public":
                continue
            self._add(
                "component",
                f"{path}.{variable.name}",
                variable,
                path,
                f"{variable.full_type} :: {variable.name}",
                module=module,
                after=record["line"],
            )
        for binding in ftype.boundprocs:
            if binding.permission != "public":
                continue
            target = ", ".join(str(name) for name in binding.bindings)
            kind = "deferred" if binding.deferred else "procedure"
            self._add(
                "binding",
                f"{path}.{binding.name}",
                binding,
                path,
                f"{kind} :: {binding.name} => {target}"
                if target and target != binding.name
                else f"{kind} :: {binding.name}",
                module=module,
                after=record["line"],
            )

    def _variable(self, variable: Dynamic, module: str) -> None:
        """Record one public module variable or named constant."""
        head = variable.full_type
        if variable.parameter:
            head += ", parameter"
        signature = f"{head} :: {variable.name}"
        if variable.initial:
            signature += f" = {variable.initial}"
        self._add(
            "variable",
            f"{module}.{variable.name}",
            variable,
            module,
            signature,
            module=module,
        )

    def _interface(self, interface: Dynamic, module: str) -> None:
        """Record one generic interface with its member procedures."""
        procedures = [
            proc.name
            for proc in list(interface.subroutines)
            + list(interface.functions)
            + list(getattr(interface, "modprocs", []))
        ]
        self._add(
            "interface",
            f"{module}.{interface.name}",
            interface,
            module,
            f"interface {interface.name}",
            module=module,
            members=sorted(procedures),
        )

    def module(self, module: Dynamic) -> None:
        """Record one module and everything public in it."""
        self._add(
            "module",
            module.name,
            module,
            "",
            f"module {module.name}",
            module=module.name,
        )
        name = module.name
        for variable in module.variables:
            if variable.permission == "public":
                self._variable(variable, name)
        for ftype in module.types:
            if ftype.permission == "public":
                self._type(ftype, name)
        for interface in module.interfaces:
            if interface.permission == "public":
                self._interface(interface, name)
        procedures = [*module.functions, *module.subroutines, *module.absinterfaces]
        for procedure in procedures:
            if procedure.permission == "public":
                self._procedure(procedure, name, name)


def dump(root: str) -> str:
    """Return the JSON text of the sources under one root, or raise on any failure."""
    settings_class = import_module("ford.settings").ProjectSettings
    project_class = import_module("ford.fortran_project").Project
    settings = settings_class(
        src_dir=[pathlib.Path(root)],
        project_url="",
        graph=False,
        quiet=True,
        warn=False,
    )
    project = project_class(settings)
    parsed = {file.path for file in project.files}
    found = import_module("ford.fortran_project").find_all_files(settings)
    unread = sorted(
        pathlib.Path(path).relative_to(root).as_posix()
        for path in (str(source) for source in found)
        if path not in parsed
    )
    if unread:
        msg = f"FORD cannot read {', '.join(unread)}; see its warning above"
        raise RuntimeError(msg)
    if not project.files:
        msg = "no Fortran source files found"
        raise RuntimeError(msg)
    project.correlate()
    dumper = _Dumper(root)
    for module in sorted(project.modules, key=lambda m: m.name):
        dumper.module(module)
    document = {
        "format": FORMAT,
        "ford": _version(),
        "python": platform.python_version(),
        "objects": dumper.objects,
    }
    return json.dumps(document, sort_keys=True, indent=1)


def main(argv: Sequence[str]) -> int:
    """Run the dump and return the exit code."""
    args = _parse(argv)
    try:
        text = dump(args.root)
    except (RuntimeError, OSError, ValueError, TypeError, LookupError) as error:
        sys.stderr.write(f"ford_dump: {error}\n")
        return 1
    pathlib.Path(args.out).write_text(text, encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
