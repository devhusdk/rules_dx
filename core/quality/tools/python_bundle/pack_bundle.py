"""Packs a bundle directory into a reproducible tar.gz."""

import gzip
import hashlib
import sys
import tarfile
from pathlib import Path, PurePosixPath

LINKED_TREE = "python/"


def _digest(path: Path) -> bytes:
    """Return the SHA-256 of one file."""
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").digest()


def _normalized(info: tarfile.TarInfo) -> tarfile.TarInfo:
    """Drop the owner and time of one entry."""
    info.mtime = 0
    info.uid = info.gid = 0
    info.uname = info.gname = ""
    return info


def pack(root: Path, out: Path, *, link_duplicates: bool) -> None:
    """Write root to out; with link_duplicates, a repeated interpreter file becomes a relative symlink to its first copy."""
    names = sorted(
        [".", *(path.relative_to(root).as_posix() for path in root.rglob("*"))]
    )
    first: dict[tuple[bytes, int], str] = {}
    with (
        out.open("wb") as raw,
        gzip.GzipFile("", "wb", 9, raw, mtime=0) as packed,
        tarfile.open(fileobj=packed, mode="w", format=tarfile.GNU_FORMAT) as archive,
    ):
        for name in names:
            path = root / name
            info = _normalized(
                archive.gettarinfo(path, "." if name == "." else "./" + name)
            )
            if (
                link_duplicates
                and info.isreg()
                and info.size
                and name.startswith(LINKED_TREE)
            ):
                original = first.setdefault((_digest(path), info.mode), name)
                if original != name:
                    info.type = tarfile.SYMTYPE
                    info.linkname = (
                        PurePosixPath(original)
                        .relative_to(PurePosixPath(name).parent, walk_up=True)
                        .as_posix()
                    )
                    info.size = 0
                    archive.addfile(info)
                    continue
            if info.isreg():
                with path.open("rb") as source:
                    archive.addfile(info, source)
            else:
                archive.addfile(info)


if __name__ == "__main__":
    bundle_root, archive_path, windows = sys.argv[1:]
    pack(Path(bundle_root), Path(archive_path), link_duplicates=windows != "true")
