"""Writes the patches dx generate gives consumers as Starlark data."""

import argparse
import json
import sys
from collections.abc import Collection, Iterable, Sequence
from pathlib import Path
from typing import Any

Override = dict[str, Any]


def _patch(name: str, path: str) -> str:
    """Return the ROOT_ONLY_PATCHES entry of a patch of the module."""
    return f"{name}:{path.rpartition('/')[2]}"


def _refuse(entries: Iterable[str], problem: str) -> None:
    """Fail on the first entry of patches/users.bzl that has the problem."""
    for entry in sorted(entries):
        msg = f"patches/users.bzl: {problem.format(entry)}"
        raise SystemExit(msg)


def plan(
    overrides: Iterable[Override],
    users: Collection[str],
    root_only: Collection[str] = frozenset(),
) -> list[Override]:
    """Return the patched overrides without the patches only the root module applies."""
    patched = [override for override in overrides if override["patches"]]
    names = {override["name"] for override in patched}
    applied = {
        _patch(override["name"], path)
        for override in patched
        for path in override["patches"]
    }
    _refuse(
        set(root_only) - applied,
        "ROOT_ONLY_PATCHES lists {}, which MODULE.bazel does not apply",
    )
    _refuse(
        set(users) - names,
        "USER_MODULES lists {}, which MODULE.bazel does not patch",
    )
    _refuse(
        names - set(users),
        "MODULE.bazel patches {}; list it in USER_MODULES",
    )
    return [
        override
        | {
            "patches": [
                path
                for path in override["patches"]
                if _patch(override["name"], path) not in root_only
            ]
        }
        for override in patched
    ]


def bzl(modules: Sequence[Override]) -> str:
    """Return the .bzl that holds the planned modules."""
    return "\n".join(
        [
            (
                '"""Generated from MODULE.bazel and patches/users.bzl by '
                "//patches:shipped_generated; "
                'refresh with `bazel run //patches:update_generated`."""'
            ),
            "",
            'visibility("private")',
            "",
            f'SHIPPED = json.decode("""{json.dumps(modules, indent=2)}""")',
            "",
        ]
    )


def main(argv: Sequence[str]) -> None:
    """Read the patches of MODULE.bazel and write the .bzl."""
    parser = argparse.ArgumentParser()
    parser.add_argument("--patches", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--user", action="append", default=[])
    parser.add_argument("--root-only", action="append", default=[])
    args = parser.parse_args(argv[1:])
    found = json.loads(Path(args.patches).read_text(encoding="utf-8"))
    modules = plan(found["overrides"], set(args.user), set(args.root_only))
    with Path(args.out).open("w", encoding="utf-8", newline="\n") as handle:
        handle.write(bzl(modules))


if __name__ == "__main__":
    main(sys.argv)
