"""Tests for the host glibc check."""

import gzip
import io
import json
import os
import struct
import sys
import tarfile
import zipfile
from pathlib import Path
from typing import Literal

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent))

import host_glibc

BSDTAR = Path(os.environ["DX_BSDTAR"]).resolve()
PINS: host_glibc.Pins = {
    "floor": "2.35",
    "archives": {
        "aa": {"name": "old", "url": "https://example.com/old", "floor": "2.17"},
        "bb": {"name": "new", "url": "https://example.com/new"},
    },
}


def elf(version: str) -> bytes:
    """Return a shared library that needs one glibc version."""
    names = f"\0GLIBC_{version}\0".encode()
    needs = struct.pack("<HHIIIIHHII", 1, 1, 0, 16, 0, 0, 0, 0, 1, 0)
    names_at = 64 + 2 * 56
    needs_at = names_at + len(names)
    dynamic_at = needs_at + len(needs)
    tags = (5, names_at, 0x6FFFFFFE, needs_at, 0x6FFFFFFF, 1, 0, 0)
    dynamic = struct.pack("<8Q", *tags)
    size = dynamic_at + len(dynamic)
    return b"".join(
        (
            b"\x7fELF\x02\x01\x01" + bytes(9),
            struct.pack("<HHIQQQI6H", 3, 62, 1, 0, 64, 0, 0, 64, 56, 2, 0, 0, 0),
            struct.pack("<IIQQQQQQ", 1, 4, 0, 0, 0, size, size, 1),
            struct.pack("<IIQQQQQQ", 2, 4, *[dynamic_at] * 3, *[len(dynamic)] * 2, 8),
            names,
            needs,
            dynamic,
        )
    )


def tar(files: dict[str, bytes], mode: Literal["w:", "w:gz", "w:xz"] = "w:gz") -> bytes:
    """Return a tar archive of the files."""
    out = io.BytesIO()
    with tarfile.open(fileobj=out, mode=mode) as archive:
        for name, content in files.items():
            member = tarfile.TarInfo(name)
            member.size = len(content)
            archive.addfile(member, io.BytesIO(content))
    return out.getvalue()


def zipped(files: dict[str, bytes]) -> bytes:
    """Return a zip archive of the files."""
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as archive:
        for name, content in files.items():
            archive.writestr(name, content)
    return out.getvalue()


def deb(data: bytes) -> bytes:
    """Return a Debian package whose control part has an odd size."""
    out = b"!<arch>\n"
    for name, content in (("control.tar.gz", b"odd"), ("data.tar.gz", data)):
        out += f"{name:<48}{len(content):<10}`\n".encode() + content
        out += b"\n" * (len(content) % 2)
    return out


@pytest.mark.parametrize(
    ("content", "expected"),
    [
        (elf("2.17"), "2.17"),
        (tar({"a": elf("2.4"), "b": elf("2.34"), "c": elf("2.9")}), "2.34"),
        (tar({"data.tar.gz": tar({"a": elf("2.31")})}, "w:"), "2.31"),
        (zipped({"lib.jar": zipped({"a.so": elf("2.27")}), "x/": b""}), "2.27"),
        (deb(tar({"a": elf("2.35")}, "w:xz")), "2.35"),
        (tar({"man.gz": gzip.compress(b"text"), "a": elf("2.28")}), "2.28"),
        (tar({"readme": b"text"}), None),
    ],
    ids=["elf", "tar", "gem", "zip", "deb", "compressed_text", "no_program"],
)
def test_needed_glibc(tmp_path: Path, content: bytes, expected: str | None) -> None:
    """The newest version any program in the archive needs is found."""
    path = tmp_path / "archive"
    path.write_bytes(content)
    assert host_glibc.needed_glibc(path, BSDTAR) == expected


def test_dropped_programs_do_not_count(tmp_path: Path) -> None:
    """Only the dropped paths themselves and the files below them are left out."""
    path = tmp_path / "archive"
    path.write_bytes(
        tar(
            {
                "t/bin/gui": elf("2.38"),
                "t/extra/a.so": elf("2.37"),
                "t/lib/bin/gui": elf("2.31"),
                "t/bin/tool": elf("2.17"),
            }
        )
    )
    dropped = ["t/bin/gui", "t/extra"]
    assert host_glibc.needed_glibc(path, BSDTAR, dropped) == "2.31"


@pytest.mark.parametrize(
    "content",
    [b"not an archive", tar({"a": elf("2.31") + bytes(99_999)}, "w:")[:9_999]],
    ids=["unknown", "cut_off"],
)
def test_unreadable_archive_is_an_error(tmp_path: Path, content: bytes) -> None:
    """An archive that cannot be read is not recorded as needing no glibc."""
    path = tmp_path / "archive"
    path.write_bytes(content)
    with pytest.raises(host_glibc.UnreadableError, match="tar: "):
        host_glibc.needed_glibc(path, BSDTAR)


@pytest.mark.parametrize(
    ("record", "tool", "expected"),
    [
        ({"aa": "2.4", "bb": "2.35"}, None, []),
        (
            {"aa": None, "bb": "2.36"},
            "2.39",
            [
                "new needs glibc 2.36, but its floor is 2.35",
                "lint/linux_x86_64 needs glibc 2.39, but its floor is 2.35",
            ],
        ),
        (
            {"aa": "2.18", "bb": "2.18"},
            None,
            ["old needs glibc 2.18, but its floor is 2.17"],
        ),
        (
            {"aa": "2.17", "cc": "2.17"},
            "2.35",
            [
                "new is not measured; run `dx run //tools/host_glibc:update`",
                "cc is measured but not pinned; run `dx run //tools/host_glibc:update`",
            ],
        ),
    ],
    ids=["at_floor", "above_floor", "above_own_floor", "stale_record"],
)
def test_problems(
    record: host_glibc.Record, tool: str | None, expected: list[str]
) -> None:
    """Tools above their floor, unmeasured pins and unpinned records are named."""
    tools = {"lint": {"linux_x86_64": {"abi_floor": {"libc": tool}}}}
    found = host_glibc.problems(PINS, tools, record)
    assert sorted(found) == sorted(expected)


def test_refresh_measures_only_new_pins(tmp_path: Path) -> None:
    """Measured pins are not fetched again and unpinned ones are dropped."""
    path = tmp_path / "measured.json"
    path.write_text('{"aa": "2.17", "cc": "2.31"}', encoding="utf-8")
    fetched = []

    def measure(sha256: str, pin: host_glibc.Archive) -> str | None:
        fetched.append((sha256, pin["url"]))

    host_glibc.refresh(PINS, path, measure)
    assert fetched == [("bb", "https://example.com/new")]
    assert json.loads(path.read_text(encoding="utf-8")) == {"aa": "2.17", "bb": None}


def test_refresh_keeps_what_it_measured_before_a_failure(tmp_path: Path) -> None:
    """A failed download does not lose the archives measured before it."""
    path = tmp_path / "measured.json"
    path.write_text("{}", encoding="utf-8")

    def measure(sha256: str, pin: host_glibc.Archive) -> str | None:
        if sha256 == "bb":
            sys.exit(f"cannot fetch {pin['url']}")
        return "2.17"

    with pytest.raises(SystemExit):
        host_glibc.refresh(PINS, path, measure)
    assert json.loads(path.read_text(encoding="utf-8")) == {"aa": "2.17"}
