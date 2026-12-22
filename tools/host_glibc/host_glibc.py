"""Check that every pinned Linux tool runs on the declared host glibc."""

import argparse
import contextlib
import hashlib
import io
import json
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from collections.abc import Callable, Iterator, Sequence
from pathlib import Path
from typing import IO, TypedDict

import update

type Record = dict[str, str | None]

_REFRESH = "dx run //tools/host_glibc:update"
_MAGIC_SIZE = 8
_DEB = b"!<arch>\n"
_ZIP = b"PK\x03\x04"
_ZSTD = b"\x28\xb5\x2f\xfd"
_MEASURED = (update.ELF_MAGIC, _ZIP, _ZSTD, b"\x1f\x8b", b"\xfd7zXZ\x00", b"BZh")
_AR_HEADER_SIZE = 60
_AR_SIZE_FIELD = slice(48, 58)


class Archive(TypedDict):
    """One pinned Linux archive."""

    name: str
    url: str


class Pins(TypedDict):
    """The host floor and the pinned Linux archives by sha256."""

    floor: str
    archives: dict[str, Archive]


def _version(text: str) -> tuple[int, ...]:
    return tuple(int(part) for part in text.split("."))


def deb_data(path: Path) -> Iterator[IO[bytes]]:
    """Yield the data part of a Debian package without its padding byte."""
    with path.open("rb") as handle:
        handle.seek(len(_DEB))
        while header := handle.read(_AR_HEADER_SIZE):
            size = int(header[_AR_SIZE_FIELD])
            body = handle.read(size + size % 2)[:size]
            if header.startswith(b"data.tar"):
                yield io.BytesIO(body)


def _members(path: Path, magic: bytes) -> Iterator[IO[bytes]]:
    if magic == _DEB:
        yield from deb_data(path)
    elif magic.startswith(_ZIP):
        with zipfile.ZipFile(path) as archive:
            for name in archive.namelist():
                with archive.open(name) as stream:
                    yield stream
    else:
        with tarfile.open(path) as archive:
            for member in archive:
                stream = archive.extractfile(member) if member.isfile() else None
                if stream is not None:
                    yield stream


def needed_glibc(path: Path) -> str | None:
    """Return the newest glibc an ELF file, or any program in an archive, needs."""
    with path.open("rb") as handle:
        magic = handle.read(_MAGIC_SIZE)
    if magic.startswith(update.ELF_MAGIC):
        return update.abi_floor(path)["libc"]
    found: list[str | None] = []
    with tempfile.TemporaryDirectory() as directory:
        member = Path(directory) / "member"
        if magic.startswith(_ZSTD):
            zstd = update.require_tool("zstd")
            subprocess.run([zstd, "-dqo", str(member), str(path)], check=True)
            return needed_glibc(member)
        for stream in _members(path, magic):
            head = stream.read(_MAGIC_SIZE)
            if not head.startswith(_MEASURED):
                continue
            with member.open("wb") as copy:
                copy.write(head)
                shutil.copyfileobj(stream, copy)
            with contextlib.suppress(tarfile.ReadError):
                found.append(needed_glibc(member))
    return max(filter(None, found), key=_version, default=None)


def problems(pins: Pins, tools: update.Spec, record: Record) -> list[str]:
    """Return each tool above the floor and each gap between the pins and the record."""
    archives = pins["archives"]
    floor = pins["floor"]
    needs = [(pin["name"], record.get(sha256)) for sha256, pin in archives.items()]
    needs += [
        (f"{tool}/{platform}", entry["abi_floor"]["libc"])
        for tool, platforms in tools.items()
        for platform, entry in platforms.items()
    ]
    above = [
        f"{name} needs glibc {glibc}, but the host floor is {floor}"
        for name, glibc in needs
        if glibc is not None and _version(glibc) > _version(floor)
    ]
    unmeasured = [
        f"{pin['name']} is not measured; run `{_REFRESH}`"
        for sha256, pin in archives.items()
        if sha256 not in record
    ]
    unpinned = [
        f"{sha256} is measured but not pinned; run `{_REFRESH}`"
        for sha256 in record.keys() - archives.keys()
    ]
    return sorted(above) + sorted(unmeasured) + sorted(unpinned)


def _measure(sha256: str, url: str) -> str | None:
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "archive"
        update.download(url, path)
        with path.open("rb") as handle:
            found = hashlib.file_digest(handle, "sha256").hexdigest()
        if found != sha256:
            sys.exit(f"host_glibc: {url} has sha256 {found}, but the pin is {sha256}")
        return needed_glibc(path)


def _save(path: Path, record: Record) -> None:
    text = json.dumps(record, indent=2, sort_keys=True)
    path.write_text(text + "\n", encoding="utf-8")


def refresh(
    pins: Pins, path: Path, measure: Callable[[str, str], str | None] = _measure
) -> None:
    """Measure the pinned archives the record at path lacks and drop unpinned ones."""
    archives = pins["archives"]
    record: Record = json.loads(path.read_text(encoding="utf-8"))
    kept = {sha256: record[sha256] for sha256 in record.keys() & archives.keys()}
    _save(path, kept)
    for sha256, pin in archives.items():
        if sha256 not in kept:
            kept[sha256] = measure(sha256, pin["url"])
            _save(path, kept)


def main(argv: Sequence[str]) -> int:
    """Check the record, or refresh it first, and return the process exit code."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pins", type=Path)
    parser.add_argument("tools", type=Path)
    parser.add_argument("record", type=Path)
    parser.add_argument("--update", action="store_true")
    args = parser.parse_args(argv)
    pins: Pins = json.loads(args.pins.read_text(encoding="utf-8"))
    tools: update.Spec = json.loads(args.tools.read_text(encoding="utf-8"))
    path: Path = args.record
    if args.update:
        path = Path(os.environ["BUILD_WORKSPACE_DIRECTORY"]) / path
        refresh(pins, path)
    found = problems(pins, tools, json.loads(path.read_text(encoding="utf-8")))
    sys.stderr.writelines(f"host_glibc: {problem}\n" for problem in found)
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
