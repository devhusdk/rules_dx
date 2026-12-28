"""Writes one language's standard library names, read from its own distribution files."""

import re
import struct
import sys
import tomllib
import zipfile
from collections.abc import Iterator
from pathlib import Path

import dotnet_metadata

SOURCES_SUFFIX = "-sources.jar"
PACKAGE_CLAUSE = re.compile(rb"^package\s+([\w.]+)", re.MULTILINE)
CLASS_MAGIC = 0xCAFEBABE
ACC_PUBLIC = 0x0001
CONST_UTF8 = 1
MIN_ARGS = 3
MODULE_KEYWORDS = frozenset({"module", "and"})
RUBY_BUILTINS = frozenset(
    {"complex", "enumerator", "fiber", "rational", "ruby2_keywords", "thread"}
)
WIDE_CONSTANTS = frozenset({5, 6})
CONSTANT_SIZES = {
    3: 4,
    4: 4,
    5: 8,
    6: 8,
    7: 2,
    8: 2,
    9: 4,
    10: 4,
    11: 4,
    12: 4,
    15: 3,
    16: 2,
    17: 4,
    18: 4,
    19: 2,
    20: 2,
}
OCAML_TOKEN = re.compile(
    r"""
    (?P<open_comment>\(\*) | (?P<close_comment>\*\))
    | "(?:\\.|[^"\\])*"
    | \{(?P<tag>[a-z_]*)\|.*?\|(?P=tag)\}
    | '(?:\\[^']+|[^\\'])'
    | (?P<word>[A-Za-z_][A-Za-z0-9_']*|\S)
    """,
    re.VERBOSE | re.DOTALL,
)
OCAML_OPENERS = frozenset({"sig", "struct", "object", "begin"})


class ClassReader:
    """Reads the big-endian fields of a class file."""

    def __init__(self, data: bytes) -> None:
        """Start at the first byte of data."""
        self.data = data
        self.at = 0

    def take(self, size: int) -> bytes:
        """Return the next size bytes."""
        chunk = self.data[self.at : self.at + size]
        if len(chunk) != size:
            message = "class file ends early"
            raise ValueError(message)
        self.at += size
        return chunk

    def number(self, layout: str) -> int:
        """Return the next number stored as the struct layout."""
        return int.from_bytes(self.take(struct.calcsize(layout)))

    def u1(self) -> int:
        """Return the next byte."""
        return self.number(">B")

    def u2(self) -> int:
        """Return the next two-byte number."""
        return self.number(">H")

    def u4(self) -> int:
        """Return the next four-byte number."""
        return self.number(">I")

    def members(self) -> Iterator[tuple[int, int]]:
        """Yield the access flags and name index of each field or method."""
        for _ in range(self.u2()):
            access, name = self.u2(), self.u2()
            self.u2()
            for _ in range(self.u2()):
                self.u2()
                self.take(self.u4())
            yield access, name


def method_names(data: bytes) -> list[str]:
    """Return the names of the public methods of a class file."""
    reader = ClassReader(data)
    magic = reader.u4()
    if magic != CLASS_MAGIC:
        message = f"magic {magic:#x} is not a class file"
        raise ValueError(message)
    reader.take(4)
    texts: dict[int, str] = {}
    count = reader.u2()
    index = 1
    while index < count:
        tag = reader.u1()
        if tag == CONST_UTF8:
            texts[index] = reader.take(reader.u2()).decode("utf-8", errors="replace")
        elif tag in CONSTANT_SIZES:
            reader.take(CONSTANT_SIZES[tag])
        else:
            message = f"unknown constant tag {tag}"
            raise ValueError(message)
        index += 2 if tag in WIDE_CONSTANTS else 1
    reader.take(6)
    reader.take(2 * reader.u2())
    list(reader.members())
    return [texts[name] for access, name in reader.members() if access & ACC_PUBLIC]


def entries(jar: str, suffix: str) -> Iterator[tuple[zipfile.ZipFile, str, str]]:
    """Yield each entry of jar ending in suffix, with its name without the suffix."""
    with zipfile.ZipFile(jar) as archive:
        for entry in archive.namelist():
            if entry.endswith(suffix) and not entry.startswith("META-INF/"):
                yield archive, entry, entry.removesuffix(suffix)


def module_packages(package: str, class_name: str) -> tuple[list[str], bool]:
    """Return the packages a Scala module class opens, and whether every segment of its name is one."""
    packages: list[str] = []
    if not class_name.endswith("$"):
        return packages, False
    for segment in class_name.removesuffix("$").split("$"):
        if segment == "package":
            continue
        if not segment[:1].islower():
            return packages, False
        package += "." + segment
        packages.append(package)
    return packages, True


def package_names(jar: str) -> Iterator[str]:
    """Yield the packages of a class jar or a Kotlin sources jar."""
    if jar.endswith(SOURCES_SUFFIX):
        for archive, entry, _ in entries(jar, ".kt"):
            clause = PACKAGE_CLAUSE.search(archive.read(entry))
            if clause:
                yield str(clause[1], "utf-8")
        return
    for _, _, name in entries(jar, ".class"):
        directory, separator, class_name = name.rpartition("/")
        if separator:
            package = directory.replace("/", ".")
            yield package
            yield from module_packages(package, class_name)[0]


def member_names(jar: str) -> Iterator[str]:
    """Yield the classes and module members of a Scala library jar."""
    for archive, entry, name in entries(jar, ".class"):
        directory, separator, class_name = name.rpartition("/")
        if not separator:
            continue
        package = directory.replace("/", ".")
        if "$" not in class_name and class_name != "package":
            yield f"{package}.{class_name}"
            continue
        modules, whole = module_packages(package, class_name)
        predef = package == "scala" and class_name == "Predef$"
        if not whole and not predef:
            continue
        if modules:
            package = modules[-1]
        for method in method_names(archive.read(entry)):
            if (
                "$" not in method
                and "<" not in method
                and (not predef or method[:1].isupper())
            ):
                yield f"{package}.{method}"


def ocaml_words(source: str) -> Iterator[str]:
    """Yield the words and symbols of OCaml source outside comments and literals."""
    comments = 0
    for match in OCAML_TOKEN.finditer(source):
        if match["open_comment"]:
            comments += 1
        elif match["close_comment"]:
            comments -= 1
        elif match["word"] and not comments:
            yield str(match["word"])


def submodules(interface: str) -> set[str]:
    """Return the modules an OCaml interface declares at its top level."""
    words = list(ocaml_words(interface))
    names: set[str] = set()
    depth = 0
    for index, word in enumerate(words):
        if word in OCAML_OPENERS:
            depth += 1
        elif word == "end":
            depth -= 1
        elif depth == 0 and word in MODULE_KEYWORDS:
            before = words[index - 1] if index else ""
            after = words[index + 1 : index + 3]
            if word == "module" and before in {"(", "with", "and"}:
                continue
            if after[:1] == ["rec"]:
                after = after[1:]
            if after and after[0][:1].isupper():
                names.add(after[0])
    return names


def interface_line(file: str) -> str:
    """Return the module an OCaml interface file defines, followed by its submodules."""
    stem = Path(file).name.removesuffix(".mli")
    source = Path(file).read_text(encoding="utf-8", errors="replace")
    return " ".join([stem[:1].upper() + stem[1:], *sorted(submodules(source))])


def julia_stdlibs(files: list[str]) -> Iterator[str]:
    """Yield the name and UUID of each standard library of a Julia source tree."""
    tables = {
        Path(file).name: tomllib.loads(Path(file).read_text(encoding="utf-8"))
        for file in files
        if file.endswith(".toml")
    }
    uuids = {
        entry["name"]: uuid
        for uuid, entry in tables["Registry.toml"]["packages"].items()
    }
    for name, stanzas in tables["Manifest.toml"]["deps"].items():
        uuids[name] = stanzas[0]["uuid"]
    names = set(tables["Manifest.toml"]["deps"]) | {
        Path(file).name.removesuffix(".version")
        for file in files
        if file.endswith(".version")
    }
    for name in names:
        yield f"{name} {uuids[name]}"


def registration_fields(configuration: str) -> dict[str, str]:
    """Return the fields of one GHC package configuration."""
    found: dict[str, str] = {}
    name = ""
    for line in configuration.splitlines():
        key, separator, value = line.partition(":")
        starts = bool(separator) and not line.startswith(" ")
        if starts:
            name = key
        found[name] = found.get(name, "") + " " + (value if starts else line)
    return found


def haskell_lines(files: list[str]) -> set[str]:
    """Return each module GHC package configurations expose, followed by its package."""
    owners: dict[str, str] = {}
    for file in files:
        found = registration_fields(Path(file).read_text(encoding="utf-8"))
        package = found.get("name", "").strip()
        if not package:
            message = f"{file}: the package configuration has no name"
            raise ValueError(message)
        for item in found.get("exposed-modules", "").split(","):
            module, reexport, _ = item.partition(" from ")
            if reexport and package != "base":
                continue
            for name in module.split():
                known = owners.get(name)
                if known is not None and "base" not in {known, package}:
                    message = f"{known} and {package} both own {name}"
                    raise ValueError(message)
                if known != "base":
                    owners[name] = package
    return {f"{module} {package}" for module, package in owners.items()}


def otp_line(beam: str) -> str:
    """Return the module of an OTP beam file, followed by its application."""
    path = Path(beam)
    return (
        f"{path.name.removesuffix('.beam')} {path.parent.parent.name.rsplit('-', 1)[0]}"
    )


def ruby_feature(file: str) -> str:
    """Return the name that requires a file of a Ruby standard library."""
    name = file.split("/stdlib/", 1)[1]
    if name.startswith("x86_64-linux/"):
        name = name.removeprefix("x86_64-linux/")
    return name.rsplit(".", 1)[0]


def ruby_features(files: list[str]) -> set[str]:
    """Return every name a Ruby program requires without a gem."""
    return {ruby_feature(file) for file in files} | RUBY_BUILTINS


def collect(mode: str, inputs: list[str]) -> set[str]:
    """Return the lines mode reads from inputs."""
    if mode == "beams":
        return {
            Path(beam).name.removeprefix("Elixir.").removesuffix(".beam")
            for beam in inputs
        }
    if mode == "otp":
        return {otp_line(beam) for beam in inputs}
    whole = {
        "haskell": haskell_lines,
        "julia": julia_stdlibs,
        "ruby": ruby_features,
    }
    if mode in whole:
        return set(whole[mode](inputs))
    readers_of_assemblies = {
        "namespaces": dotnet_metadata.namespaces,
        "fsharp": dotnet_metadata.fsharp_names,
    }
    if mode in readers_of_assemblies:
        return {
            name
            for assembly in dotnet_metadata.read_libraries(inputs)
            for name in readers_of_assemblies[mode](assembly)
        }
    if mode == "interfaces":
        return {interface_line(file) for file in inputs}
    readers = {"packages": package_names, "members": member_names}
    if mode not in readers:
        message = f"unknown mode {mode!r}"
        raise ValueError(message)
    return {name for jar in inputs for name in readers[mode](jar)}


def expand(inputs: list[str]) -> list[str]:
    """Return the inputs, reading each @file as one input per line."""
    expanded: list[str] = []
    for item in inputs:
        if item.startswith("@"):
            expanded += Path(item[1:]).read_text(encoding="utf-8").splitlines()
        else:
            expanded.append(item)
    return expanded


def main(args: list[str]) -> None:
    """Write the sorted names to the output file."""
    if len(args) < MIN_ARGS:
        message = "usage: stdlibgen <packages|members|beams|interfaces|julia|otp|ruby|haskell|namespaces|fsharp> <out> <input>..."
        raise SystemExit(message)
    mode, out, *inputs = args
    text = "".join(line + "\n" for line in sorted(collect(mode, expand(inputs))))
    Path(out).write_text(text, encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main(sys.argv[1:])
