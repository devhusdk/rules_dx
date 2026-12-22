"""Check that every pinned Linux tool runs on the glibc declared for it."""

import argparse
import contextlib
import functools
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
from collections.abc import Callable, Iterable, Iterator, Sequence
from pathlib import Path
from typing import IO, NotRequired, TypedDict

import update

type Record = dict[str, str | None]

_REFRESH = "dx run //tools/host_glibc:update"
_MAGIC_SIZE = 8
_MEASURED = (
    update.ELF_MAGIC,
    b"!<arch>\n",
    b"PK\x03\x04",
    b"\x28\xb5\x2f\xfd",
    b"\x1f\x8b",
    b"\xfd7zXZ\x00",
    b"BZh",
)


class UnreadableError(Exception):
    """A file that is no archive or a damaged one."""


class Archive(TypedDict):
    """One pinned Linux archive, with its own floor and the paths we delete, if any."""

    name: str
    url: str
    dropped: NotRequired[list[str]]
    floor: NotRequired[str]


class Pins(TypedDict):
    """The host floor and the pinned Linux archives by sha256."""

    floor: str
    archives: dict[str, Archive]


def _version(text: str) -> tuple[int, ...]:
    return tuple(int(part) for part in text.split("."))


def _members(path: Path, bsdtar: Path, dropped: Iterable[str]) -> Iterator[IO[bytes]]:
    excludes = [f"--exclude=^{name}" for name in dropped]
    command = [str(bsdtar), "-cf", "-", *excludes, f"@{path}"]
    intact = False
    with tempfile.TemporaryFile() as log:
        with subprocess.Popen(command, stdout=subprocess.PIPE, stderr=log) as process:
            with (
                contextlib.suppress(tarfile.ReadError),
                tarfile.open(fileobj=process.stdout, mode="r|") as archive,
            ):
                for member in archive:
                    stream = archive.extractfile(member) if member.isfile() else None
                    if stream is not None:
                        yield stream
                intact = True
            process.communicate()
        if process.returncode != 0 or not intact:
            log.seek(0)
            raise UnreadableError(log.read().decode(errors="replace").strip())


def needed_glibc(path: Path, bsdtar: Path, dropped: Iterable[str] = ()) -> str | None:
    """Return the newest glibc an ELF file, or any program kept of an archive, needs."""
    with path.open("rb") as handle:
        if handle.read(_MAGIC_SIZE).startswith(update.ELF_MAGIC):
            return update.abi_floor(path)["libc"]
    found: list[str | None] = []
    with tempfile.TemporaryDirectory() as directory:
        member = Path(directory) / "member"
        for stream in _members(path, bsdtar, dropped):
            head = stream.read(_MAGIC_SIZE)
            if not head.startswith(_MEASURED):
                continue
            with member.open("wb") as copy:
                copy.write(head)
                shutil.copyfileobj(stream, copy)
            with contextlib.suppress(UnreadableError):
                found.append(needed_glibc(member, bsdtar))
    return max(filter(None, found), key=_version, default=None)


def problems(pins: Pins, tools: update.Spec, record: Record) -> list[str]:
    """Return each tool above its floor and each gap between the pins and the record."""
    archives = pins["archives"]
    needs = [
        (pin["name"], record.get(sha256), pin.get("floor", pins["floor"]))
        for sha256, pin in archives.items()
    ]
    needs += [
        (f"{tool}/{platform}", entry["abi_floor"]["libc"], pins["floor"])
        for tool, platforms in tools.items()
        for platform, entry in platforms.items()
    ]
    above = [
        f"{name} needs glibc {glibc}, but its floor is {floor}"
        for name, glibc, floor in needs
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


def _measure(bsdtar: Path, sha256: str, pin: Archive) -> str | None:
    url = pin["url"]
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "archive"
        update.download(url, path)
        with path.open("rb") as handle:
            found = hashlib.file_digest(handle, "sha256").hexdigest()
        if found != sha256:
            sys.exit(f"host_glibc: {url} has sha256 {found}, but the pin is {sha256}")
        return needed_glibc(path, bsdtar, pin.get("dropped", ()))


def _save(path: Path, record: Record) -> None:
    text = json.dumps(record, indent=2, sort_keys=True)
    path.write_text(text + "\n", encoding="utf-8")


def refresh(
    pins: Pins, path: Path, measure: Callable[[str, Archive], str | None]
) -> None:
    """Measure the pinned archives the record at path lacks and drop unpinned ones."""
    archives = pins["archives"]
    record: Record = json.loads(path.read_text(encoding="utf-8"))
    kept = {sha256: record[sha256] for sha256 in record.keys() & archives.keys()}
    _save(path, kept)
    for sha256, pin in archives.items():
        if sha256 not in kept:
            kept[sha256] = measure(sha256, pin)
            _save(path, kept)


def main(argv: Sequence[str]) -> int:
    """Check the record, or refresh it and report, and return the exit code."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pins", type=Path)
    parser.add_argument("tools", type=Path)
    parser.add_argument("record", type=Path)
    parser.add_argument("--update", type=Path, metavar="BSDTAR")
    args = parser.parse_args(argv)
    pins: Pins = json.loads(args.pins.read_text(encoding="utf-8"))
    tools: update.Spec = json.loads(args.tools.read_text(encoding="utf-8"))
    path: Path = args.record
    if args.update:
        path = Path(os.environ["BUILD_WORKSPACE_DIRECTORY"]) / path
        refresh(pins, path, functools.partial(_measure, args.update.resolve()))
    found = problems(pins, tools, json.loads(path.read_text(encoding="utf-8")))
    sys.stderr.writelines(f"host_glibc: {problem}\n" for problem in found)
    return 1 if found and not args.update else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
