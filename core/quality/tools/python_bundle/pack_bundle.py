"""Packs a bundle directory into a reproducible tar.gz."""

import gzip
import sys
import tarfile
from pathlib import Path


def _normalized(info: tarfile.TarInfo) -> tarfile.TarInfo:
    """Drop the owner, time and umask of one entry."""
    info.mode = 0o755 if info.isdir() or info.mode & 0o100 else 0o644
    info.mtime = 0
    info.uid = info.gid = 0
    info.uname = info.gname = ""
    return info


def pack(root: Path, out: Path) -> None:
    """Write root to out, sorted by name and with owners, times and umask dropped."""
    names = sorted(
        [".", *(path.relative_to(root).as_posix() for path in root.rglob("*"))]
    )
    with (
        out.open("wb") as raw,
        gzip.GzipFile("", "wb", 9, raw, mtime=0) as packed,
        tarfile.open(fileobj=packed, mode="w", format=tarfile.GNU_FORMAT) as archive,
    ):
        for name in names:
            archive.add(
                root / name,
                "." if name == "." else "./" + name,
                recursive=False,
                filter=_normalized,
            )


if __name__ == "__main__":
    bundle_root, archive_path = sys.argv[1:]
    pack(Path(bundle_root), Path(archive_path))
