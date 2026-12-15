"""Tests for the bundle packer."""

import os
import tarfile
import tempfile
import unittest
from pathlib import Path

import pack_bundle

FILES = {
    "python/bin/python": b"interpreter",
    "python/bin/python3": b"interpreter",
    "python/lib/libpython.so": b"library",
    "python/lib/libpython.so.1.0": b"library",
    "python/lib/empty_a.py": b"",
    "python/lib/empty_b.py": b"",
    "site-packages/a/LICENSE": b"license",
    "site-packages/b/LICENSE": b"license",
}


def _tree(tmp: Path) -> Path:
    """Write FILES under tmp/bundle and return that root."""
    root = tmp / "bundle"
    for name, body in FILES.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(body)
    for name in ["python/bin/python", "python/bin/python3"]:
        (root / name).chmod(0o700)
    return root


def _pack(tmp: Path, *, link_duplicates: bool, name: str = "out.tar.gz") -> Path:
    """Pack a fresh copy of FILES and return the archive path."""
    out = tmp / name
    pack_bundle.pack(_tree(tmp), out, link_duplicates=link_duplicates)
    return out


def _links(archive: Path) -> dict[str, str]:
    """Return {member: link target} for every symlink in archive."""
    with tarfile.open(archive) as packed:
        return {member.name: member.linkname for member in packed if member.issym()}


class PackBundleTest(unittest.TestCase):
    """Packs a small tree with repeated files."""

    def test_repeated_interpreter_files_become_relative_links(self) -> None:
        """Only non-empty repeats under python/ link to their first copy."""
        with tempfile.TemporaryDirectory() as tmp:
            assert _links(_pack(Path(tmp), link_duplicates=True)) == {
                "./python/bin/python3": "python",
                "./python/lib/libpython.so.1.0": "libpython.so",
            }

    def test_links_resolve_to_the_same_bytes(self) -> None:
        """An extracted link reads as the file it replaced."""
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "extracted"
            with tarfile.open(_pack(Path(tmp), link_duplicates=True)) as packed:
                packed.extractall(out, filter="tar")
            for name, body in FILES.items():
                assert (out / name).read_bytes() == body, name
            assert os.access(out / "python/bin/python3", os.X_OK)

    def test_windows_bundles_keep_copies(self) -> None:
        """Without link_duplicates every file stays a regular file."""
        with tempfile.TemporaryDirectory() as tmp:
            assert _links(_pack(Path(tmp), link_duplicates=False)) == {}

    def test_output_is_reproducible(self) -> None:
        """Two packs of one tree are byte-identical."""
        with tempfile.TemporaryDirectory() as tmp:
            first = _pack(Path(tmp), link_duplicates=True, name="a.tar.gz").read_bytes()
            assert (
                _pack(Path(tmp), link_duplicates=True, name="b.tar.gz").read_bytes()
                == first
            )


if __name__ == "__main__":
    unittest.main()
