"""Reads the public namespaces and F# modules a .NET assembly declares."""

from collections.abc import Iterator
from dataclasses import dataclass
from pathlib import Path

PE_OFFSET_AT = 0x3C
CLI_DIRECTORY = 14
PE32_PLUS = 0x20B
WIDE_STRINGS = 0x01
WIDE_GUIDS = 0x02
WIDE_BLOBS = 0x04
EXTRA_DATA = 0x40

TYPE_REF = 0x01
TYPE_DEF = 0x02
METHOD_DEF = 0x06
MEMBER_REF = 0x0A
CUSTOM_ATTRIBUTE = 0x0C
NESTED_CLASS = 0x29
EXPORTED_TYPE = 0x27

VISIBILITY = 0x7
PUBLIC = 0x1
NESTED_PUBLIC = 0x2
ATTRIBUTE_ON_TYPE = 3
CONSTRUCTOR_IS_METHOD = 2
MEMBER_OF_TYPE_DEF = 0
MEMBER_OF_TYPE_REF = 1
FORWARDED_TO_ASSEMBLY = 1
ATTRIBUTE_PROLOG = b"\x01\x00"

MAPPING_KIND = 31
MAPPING_MODULE = 7
MODULE_SUFFIX = 4

TWO_BYTE_LENGTH = 0x80
FOUR_BYTE_LENGTH = 0xC0

CODED: dict[str, tuple[int, tuple[int | None, ...]]] = {
    "TypeDefOrRef": (2, (0x02, 0x01, 0x1B)),
    "HasConstant": (2, (0x04, 0x08, 0x17)),
    "HasCustomAttribute": (
        5,
        (
            *(0x06, 0x04, 0x01, 0x02, 0x08, 0x09, 0x0A, 0x00, 0x0E, 0x17, 0x14),
            *(0x11, 0x1A, 0x1B, 0x20, 0x23, 0x26, 0x27, 0x28, 0x2A, 0x2C, 0x2B),
        ),
    ),
    "HasFieldMarshal": (1, (0x04, 0x08)),
    "HasDeclSecurity": (2, (0x02, 0x06, 0x20)),
    "MemberRefParent": (3, (0x02, 0x01, 0x1A, 0x06, 0x1B)),
    "HasSemantics": (1, (0x14, 0x17)),
    "MethodDefOrRef": (1, (0x06, 0x0A)),
    "MemberForwarded": (1, (0x04, 0x06)),
    "Implementation": (2, (0x26, 0x23, 0x27)),
    "CustomAttributeType": (3, (None, None, 0x06, 0x0A, None)),
    "ResolutionScope": (2, (0x00, 0x1A, 0x23, 0x01)),
    "TypeOrMethodDef": (1, (0x02, 0x06)),
}

SCHEMA: dict[int, tuple[int | str, ...]] = {
    0x00: (2, "string", "guid", "guid", "guid"),
    0x01: ("ResolutionScope", "string", "string"),
    0x02: (4, "string", "string", "TypeDefOrRef", "#4", "#6"),
    0x03: ("#4",),
    0x04: (2, "string", "blob"),
    0x05: ("#6",),
    0x06: (4, 2, 2, "string", "blob", "#8"),
    0x07: ("#8",),
    0x08: (2, 2, "string"),
    0x09: ("#2", "TypeDefOrRef"),
    0x0A: ("MemberRefParent", "string", "blob"),
    0x0B: (2, "HasConstant", "blob"),
    0x0C: ("HasCustomAttribute", "CustomAttributeType", "blob"),
    0x0D: ("HasFieldMarshal", "blob"),
    0x0E: (2, "HasDeclSecurity", "blob"),
    0x0F: (2, 4, "#2"),
    0x10: (4, "#4"),
    0x11: ("blob",),
    0x12: ("#2", "#20"),
    0x13: ("#20",),
    0x14: (2, "string", "TypeDefOrRef"),
    0x15: ("#2", "#23"),
    0x16: ("#23",),
    0x17: (2, "string", "blob"),
    0x18: (2, "#6", "HasSemantics"),
    0x19: ("#2", "MethodDefOrRef", "MethodDefOrRef"),
    0x1A: ("string",),
    0x1B: ("blob",),
    0x1C: (2, "MemberForwarded", "string", "#26"),
    0x1D: (4, "#4"),
    0x1E: (4, 4),
    0x1F: (4,),
    0x20: (4, 2, 2, 2, 2, 4, "blob", "string", "string"),
    0x21: (4,),
    0x22: (4, 4, 4),
    0x23: (2, 2, 2, 2, 4, "blob", "string", "string", "blob"),
    0x24: (4, "#35"),
    0x25: (4, 4, 4, "#35"),
    0x26: (4, "string", "blob"),
    0x27: (4, 4, "string", "string", "Implementation"),
    0x28: (4, 4, "string", "Implementation"),
    0x29: ("#2", "#2"),
    0x2A: (2, 2, "TypeOrMethodDef", "string"),
    0x2B: ("MethodDefOrRef", "blob"),
    0x2C: ("#42", "TypeDefOrRef"),
}


def number(data: bytes, at: int, size: int) -> int:
    """Return the little-endian number of size bytes at an offset."""
    return int.from_bytes(data[at : at + size], "little")


def metadata_offset(image: bytes) -> int:
    """Return where the CLI metadata of a PE image starts."""
    pe = number(image, PE_OFFSET_AT, 4)
    sections = number(image, pe + 6, 2)
    optional = pe + 24
    optional_size = number(image, pe + 20, 2)
    directories = optional + (112 if number(image, optional, 2) == PE32_PLUS else 96)
    table = [
        [number(image, at + 4 * field, 4) for field in range(4)]
        for at in (optional + optional_size + 40 * i + 8 for i in range(sections))
    ]

    def offset(rva: int) -> int:
        for size, start, _, raw in table:
            if start <= rva < start + size:
                return rva - start + raw
        message = f"address {rva:#x} is in no section"
        raise ValueError(message)

    header = offset(number(image, directories + 8 * CLI_DIRECTORY, 4))
    return offset(number(image, header + 8, 4))


@dataclass
class Assembly:
    """The metadata tables and heaps of one assembly."""

    tables: dict[int, list[list[int]]]
    strings: bytes
    blobs: bytes

    def text(self, at: int) -> str:
        """Return the string heap entry at an offset."""
        return self.strings[at : self.strings.index(0, at)].decode("utf-8")

    def blob(self, at: int) -> bytes:
        """Return the blob heap entry at an offset."""
        first = self.blobs[at]
        if first < TWO_BYTE_LENGTH:
            start, size = at + 1, first
        elif first < FOUR_BYTE_LENGTH:
            start, size = at + 2, (first & 0x3F) << 8 | self.blobs[at + 1]
        else:
            start = at + 4
            size = int.from_bytes(self.blobs[at : at + 4]) & 0x1FFFFFFF
        return self.blobs[start : start + size]

    def rows(self, table: int) -> list[list[int]]:
        """Return the rows of a table."""
        return self.tables.get(table, [])


def column_size(column: int | str, counts: dict[int, int], heaps: int) -> int:
    """Return how many bytes a column takes in this assembly."""
    if isinstance(column, int):
        return column
    wide = {"string": WIDE_STRINGS, "guid": WIDE_GUIDS, "blob": WIDE_BLOBS}
    if column in wide:
        return 4 if heaps & wide[column] else 2
    if column.startswith("#"):
        return 4 if counts.get(int(column[1:]), 0) >= 1 << 16 else 2
    bits, targets = CODED[column]
    largest = max(counts.get(t, 0) for t in targets if t is not None)
    return 4 if largest >= 1 << (16 - bits) else 2


def read_assembly(image: bytes) -> Assembly:
    """Return the metadata of a PE image."""
    root = metadata_offset(image)
    at = root + 16 + number(image, root + 12, 4)
    streams: dict[str, bytes] = {}
    count = number(image, at + 2, 2)
    at += 4
    for _ in range(count):
        start, size = number(image, at, 4), number(image, at + 4, 4)
        end = image.index(0, at + 8)
        name = image[at + 8 : end].decode("ascii")
        streams[name] = image[root + start : root + start + size]
        at += 8 + (end - at - 8 + 4 & ~3)
    data = streams["#~"]
    heaps = data[6]
    valid = number(data, 8, 8)
    at = 24
    counts: dict[int, int] = {}
    for table in range(64):
        if valid >> table & 1:
            counts[table] = number(data, at, 4)
            at += 4
    if heaps & EXTRA_DATA:
        at += 4
    tables: dict[int, list[list[int]]] = {}
    for table, rows in counts.items():
        sizes = [column_size(c, counts, heaps) for c in SCHEMA[table]]
        tables[table] = []
        for _ in range(rows):
            row = []
            for size in sizes:
                row.append(number(data, at, size))
                at += size
            tables[table].append(row)
    return Assembly(tables, streams["#Strings"], streams.get("#Blob", b""))


def with_ancestors(namespace: str) -> Iterator[str]:
    """Yield a namespace and every namespace that holds it."""
    parts = namespace.split(".") if namespace else []
    for end in range(1, len(parts) + 1):
        yield ".".join(parts[:end])


def namespaces(assembly: Assembly) -> Iterator[str]:
    """Yield the namespaces of the public and forwarded types of an assembly."""
    for flags, _, namespace, *_ in assembly.rows(TYPE_DEF):
        if flags & VISIBILITY == PUBLIC:
            yield from with_ancestors(assembly.text(namespace))
    for _, _, _, namespace, implementation in assembly.rows(EXPORTED_TYPE):
        if implementation & 3 == FORWARDED_TO_ASSEMBLY:
            yield from with_ancestors(assembly.text(namespace))


def constructed_type(assembly: Assembly, constructor: int) -> str:
    """Return the name of the attribute type a constructor belongs to."""
    tag, index = constructor & 7, constructor >> 3
    if tag == CONSTRUCTOR_IS_METHOD:
        owner = [r for r in assembly.rows(TYPE_DEF) if r[5] <= index][-1]
        return assembly.text(owner[1])
    parent = assembly.rows(MEMBER_REF)[index - 1][0]
    kind, row = parent & 7, parent >> 3
    if kind == MEMBER_OF_TYPE_REF:
        return assembly.text(assembly.rows(TYPE_REF)[row - 1][1])
    if kind == MEMBER_OF_TYPE_DEF:
        return assembly.text(assembly.rows(TYPE_DEF)[row - 1][1])
    return ""


def type_flags(assembly: Assembly, attribute: str) -> dict[int, int]:
    """Return the integer argument of an attribute for each type that has it."""
    found: dict[int, int] = {}
    named: dict[int, bool] = {}
    for parent, constructor, value in assembly.rows(CUSTOM_ATTRIBUTE):
        if parent & 31 != ATTRIBUTE_ON_TYPE:
            continue
        if constructor not in named:
            named[constructor] = constructed_type(assembly, constructor) == attribute
        if not named[constructor]:
            continue
        blob = assembly.blob(value)
        if blob[:2] == ATTRIBUTE_PROLOG:
            found[parent >> 5] = int.from_bytes(blob[2:6], "little")
    return found


@dataclass
class Modules:
    """The public F# modules of one assembly, by their source names."""

    assembly: Assembly
    mappings: dict[int, int]
    representations: dict[int, int]
    nested: dict[int, list[int]]

    def source_name(self, row: int) -> str:
        """Return the name source code gives the type of a row."""
        name = self.assembly.text(self.assembly.rows(TYPE_DEF)[row - 1][1])
        if self.representations.get(row, 0) & MODULE_SUFFIX:
            return name.removesuffix("Module")
        return name

    def is_module(self, row: int) -> bool:
        """Return whether the type of a row is a module."""
        return self.mappings.get(row, 0) & MAPPING_KIND == MAPPING_MODULE

    def below(self, row: int, full: str) -> Iterator[str]:
        """Yield a module and the public modules nested in it."""
        yield full
        types = self.assembly.rows(TYPE_DEF)
        for inner in self.nested.get(row, []):
            public = types[inner - 1][0] & VISIBILITY == NESTED_PUBLIC
            if public and self.is_module(inner):
                yield from self.below(inner, f"{full}.{self.source_name(inner)}")

    def public(self) -> Iterator[str]:
        """Yield the public namespaces and modules."""
        types = self.assembly.rows(TYPE_DEF)
        for row, (flags, _, namespace, *_) in enumerate(types, start=1):
            if flags & VISIBILITY != PUBLIC:
                continue
            space = self.assembly.text(namespace)
            yield from with_ancestors(space)
            if self.is_module(row):
                yield from self.below(row, f"{space}.{self.source_name(row)}")


def fsharp_names(assembly: Assembly) -> Iterator[str]:
    """Yield the namespaces and modules of an F# assembly, with and without Microsoft."""
    nested: dict[int, list[int]] = {}
    for inner, outer in assembly.rows(NESTED_CLASS):
        nested.setdefault(outer, []).append(inner)
    modules = Modules(
        assembly,
        type_flags(assembly, "CompilationMappingAttribute"),
        type_flags(assembly, "CompilationRepresentationAttribute"),
        nested,
    )
    for name in modules.public():
        yield name
        if name.startswith("Microsoft.FSharp"):
            yield name.removeprefix("Microsoft.")


def read_libraries(files: list[str]) -> Iterator[Assembly]:
    """Yield the assemblies of the files, leaving out the runtime's private ones."""
    for file in files:
        if not Path(file).name.startswith("System.Private."):
            yield read_assembly(Path(file).read_bytes())
