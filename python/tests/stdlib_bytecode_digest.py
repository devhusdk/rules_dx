"""Writes one digest over the paths and contents of an interpreter's bytecode."""

import hashlib
import sys
from pathlib import Path


def main() -> None:
    """Digest the files that the parameter file lists as name and path lines."""
    parameters, out = sys.argv[1:]
    lines = Path(parameters).read_text(encoding="utf-8").splitlines()
    files = sorted(zip(lines[::2], lines[1::2], strict=True))
    digest = hashlib.sha256()
    for name, path in files:
        content = hashlib.sha256(Path(path).read_bytes()).hexdigest()
        digest.update(f"{content}  {name}\n".encode())
    Path(out).write_text(f"{digest.hexdigest()}\n", encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
