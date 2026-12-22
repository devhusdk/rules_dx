"""Tests for the bundle packer."""

import os
import tarfile
import tempfile
import unittest
from pathlib import Path

import pack_bundle

FILES = {
    "site-packages/a/LICENSE": b"license",
    "site-packages/a/tool.exe": b"program",
    "site-packages/a_main.py": b"",
}
EXECUTABLE = "site-packages/a/tool.exe"


def _pack(tmp: Path, name: str, *, mode: int, mtime: int) -> Path:
    """Pack FILES written with that mode and time, and return the archive path."""
    root = tmp / name
    for file, body in FILES.items():
        path = root / file
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(body)
        path.chmod(mode | 0o100 if file == EXECUTABLE else mode)
        os.utime(path, (mtime, mtime))
    out = tmp / f"{name}.tar.gz"
    pack_bundle.pack(root, out)
    return out


class PackBundleTest(unittest.TestCase):
    """Packs a small site-packages tree."""

    def test_extracts_to_the_packed_files(self) -> None:
        """Every file comes back with its bytes."""
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "extracted"
            with tarfile.open(_pack(Path(tmp), "a", mode=0o600, mtime=1)) as packed:
                packed.extractall(out, filter="tar")
            extracted = {
                path.relative_to(out).as_posix(): path.read_bytes()
                for path in out.rglob("*")
                if path.is_file()
            }
            assert extracted == FILES

    def test_the_umask_and_time_of_the_build_do_not_show(self) -> None:
        """Trees that differ only in umask and time pack to the same bytes."""
        with tempfile.TemporaryDirectory() as tmp:
            first = _pack(Path(tmp), "a", mode=0o600, mtime=1)
            second = _pack(Path(tmp), "b", mode=0o664, mtime=2)
            assert first.read_bytes() == second.read_bytes()

    def test_executables_stay_executable(self) -> None:
        """Only the owner's executable bit of the input decides the packed mode."""
        with (
            tempfile.TemporaryDirectory() as tmp,
            tarfile.open(_pack(Path(tmp), "a", mode=0o600, mtime=1)) as packed,
        ):
            executable = {
                member.name
                for member in packed
                if member.isfile() and member.mode & 0o111
            }
            assert executable == {f"./{EXECUTABLE}"}


if __name__ == "__main__":
    unittest.main()
