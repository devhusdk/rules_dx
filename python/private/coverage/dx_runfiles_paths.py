"""Keep the real path of a runfile inside the runfiles of the test."""

import functools
import os
from collections.abc import Callable
from pathlib import Path


def _runfile(
    root: str, top_names: frozenset[str], real: str, realpath: Callable[[str], str]
) -> str:
    """Return the file below root that links to real, or real when there is none."""
    if real.startswith(root + os.sep):
        return real
    parts = Path(real).parts
    for start, name in enumerate(parts):
        if name in top_names:
            link = str(Path(root, *parts[start:]))
            if realpath(link) == real:
                return link
    return real


def install() -> None:
    """Make os.path.realpath, and with it Path.resolve, end at the runfile in a test that Bazel caches."""
    sources = os.environ.get("TEST_SRCDIR", "")
    workspace = os.environ.get("TEST_WORKSPACE", "")
    if not sources or not workspace or "BUILD_WORKSPACE_DIRECTORY" in os.environ:
        return
    original = os.path.realpath
    root = original(str(Path(sources, workspace)))
    if not Path(root).is_dir():
        return
    top_names = frozenset(entry.name for entry in Path(root).iterdir())

    @functools.wraps(original)
    def realpath(
        filename: os.PathLike[str] | os.PathLike[bytes] | str | bytes,
        *,
        strict: bool = False,
    ) -> str | bytes:
        real = original(filename, strict=strict)
        kept = _runfile(root, top_names, os.fsdecode(real), original)
        return os.fsencode(kept) if isinstance(real, bytes) else kept

    vars(os.path)["realpath"] = realpath
