"""Prints sys.stdlib_module_names one per line, or with --check compares stdlib_modules.txt against it."""

import os
import sys
from collections.abc import Sequence
from pathlib import Path


def lines(names: Sequence[str]) -> str:
    """Return the names one per line."""
    return "".join(name + "\n" for name in names)


def check(listed: Path, newer: Path) -> int:
    """Return 0 when listed holds the interpreter's stdlib modules and newer none of them, else report and return 1."""
    want = sorted(sys.stdlib_module_names)
    have = set(listed.read_text(encoding="utf-8").split())
    missing = [name for name in want if name not in have]
    extra = sorted(have.difference(want))
    pinned = sorted(set(newer.read_text(encoding="utf-8").split()).intersection(want))
    if pinned:
        sys.stderr.write(
            lines(
                [
                    f"in the pinned stdlib, so remove from {newer.name}: {name}"
                    for name in pinned
                ]
            )
        )
    if not missing and not extra:
        return 1 if pinned else 0
    version = f"{sys.version_info.major}.{sys.version_info.minor}"
    report = [
        (
            f"stdlib_modules.txt drifted from Python {version}; regenerate with: "
            "bazel run //gazelle/python:stdlib_dump_bin > gazelle/python/stdlib_modules.txt"
        ),
    ]
    report += [f"missing: {name}" for name in missing]
    report += [f"extra: {name}" for name in extra]
    sys.stderr.write(lines(report))
    out = os.environ.get("TEST_UNDECLARED_OUTPUTS_DIR", "")
    if out:
        Path(out, "stdlib_modules.txt").write_text(
            lines(want), encoding="utf-8", newline="\n"
        )
    return 1


def main(argv: Sequence[str]) -> int:
    """Run the check for --check <file> <newer file>, else print the module list."""
    if argv[:1] == ["--check"]:
        return check(Path(argv[1]), Path(argv[2]))
    sys.stdout.write(lines(sorted(sys.stdlib_module_names)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
