"""Copies the logs and outputs of the last test run into the evidence directory."""

import errno
import os
import shutil
import stat
import sys
from pathlib import Path

LOG = "test.log"
OUTPUTS = "test.outputs"
RESULTS = (LOG, "test.xml", "coverage.dat")
MISSING = (errno.ENOENT, errno.ENOTDIR)
WINDOWS_LINK_LOOP = 1921


class Copier:
    """Copies one tree of test logs and remembers whether a path failed."""

    def __init__(self) -> None:
        """Starts without a failure."""
        self.failed = False

    def fail(self, path: Path, error: OSError) -> None:
        """Names a path that cannot be copied."""
        sys.stderr.write(f"cannot copy {path}: {error}\n")
        self.failed = True

    def status(self, path: Path) -> os.stat_result | None:
        """Returns what a path leads to, or None if it leads to nothing."""
        try:
            return path.stat()
        except OSError as error:
            if error.errno in MISSING:
                sys.stderr.write(f"skipped, leads to nothing: {path}\n")
            elif (
                error.errno == errno.ELOOP
                or getattr(error, "winerror", None) == WINDOWS_LINK_LOOP
            ):
                sys.stderr.write(f"skipped, a link to itself: {path}\n")
            else:
                self.fail(path, error)
            return None

    def copy_file(self, source: Path, target: Path) -> None:
        """Copies one file."""
        try:
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, target)
        except OSError as error:
            self.fail(source, error)

    def walk(
        self,
        source: Path,
        target: Path,
        above: frozenset[tuple[int, int]] = frozenset(),
        *,
        outputs: bool = False,
    ) -> None:
        """Copies the logs below a directory, or every file below test outputs."""
        found = self.status(source)
        if found is None:
            return
        identity = (found.st_dev, found.st_ino)
        if identity in above:
            sys.stderr.write(f"skipped, a link to a directory it is in: {source}\n")
            return
        try:
            names = sorted(path.name for path in source.iterdir())
        except OSError as error:
            self.fail(source, error)
            return
        for name in names:
            path = source / name
            if name == OUTPUTS and not outputs and LOG not in names:
                continue
            status = self.status(path)
            if status is None:
                continue
            if stat.S_ISDIR(status.st_mode):
                self.walk(
                    path,
                    target / name,
                    above | {identity},
                    outputs=outputs or name == OUTPUTS,
                )
            elif outputs or (name in RESULTS and LOG in names):
                self.copy_file(path, target / name)


def main() -> int:
    """Copies the logs and returns 1 if one of them could not be read."""
    target = Path(os.environ["RUNNER_TEMP"]) / "evidence" / "testlogs"
    target.mkdir(parents=True, exist_ok=True)
    copier = Copier()
    copier.walk(Path("bazel-testlogs"), target)
    return int(copier.failed)


if __name__ == "__main__":
    sys.exit(main())
