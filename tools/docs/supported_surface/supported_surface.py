"""Write docs/supported-surface.md from the public Starlark files."""

import argparse
import json
import re
from collections.abc import Mapping, Sequence
from pathlib import Path

EXPORT = re.compile(r"^(?:def (?=\w+\()|(?=\w+ = ))([a-z]\w*)", re.MULTILINE)
EXTENSIONS = "extensions.bzl"
REPOSITORIES = "repositories.bzl"
PAGE = """\
# Supported Surface

Find the file to load a dx rule from, and the dx name of an upstream rule. Every
`.bzl` file that this page does not name is private: do not load it or depend on
it.

## Rules and macros

Load a rule from the file that lists it:

```starlark
load("@rules_dx//python:defs.bzl", "python_library", "python_test")
```

{rules}
## Module extensions

A module extension is what `MODULE.bazel` calls to set up a toolchain or a
dependency lock. The extensions of a language are in its `extensions.bzl`:

```starlark
python = use_extension("@rules_dx//python:extensions.bzl", "python")
```

The extensions that belong to no language are in
`@rules_dx//core:extensions.bzl`.

## Repository rules

`MODULE.bazel` calls these through `use_repo_rule`:

{repositories}
## Rule names

dx names rules `<language>_<kind>`, so `py_library` is `python_library`,
`ts_project` is `typescript_library` and `kt_jvm_library` is `kotlin_library`.
Look up the rule you use today to find the dx rule that replaces it.

You don't need `rules_erlang` or `rules_elixir` in `MODULE.bazel`: rules_dx
builds Erlang and Elixir with rules of its own.

{names}"""

Upstream = Mapping[str, Mapping[str, Mapping[str, str]]]


def exports(labels: Sequence[str], sources: Mapping[str, str]) -> dict[str, list[str]]:
    """Return the sorted rules and macros of each public file that has any."""
    found = {
        label: sorted(
            set(EXPORT.findall(sources[label.removeprefix("//").replace(":", "/")]))
        )
        for label in sorted(labels)
    }
    return {label: names for label, names in found.items() if names}


def table(header: Sequence[str], rows: Sequence[Sequence[str]]) -> str:
    """Render a Markdown table."""
    lines = [header, ["---"] * len(header), *rows]
    return "".join(f"| {' | '.join(line)} |\n" for line in lines)


def file_table(files: Mapping[str, list[str]], title: str) -> str:
    """Render one row per file with the names it exports."""
    return table(
        ["File", title],
        [
            [f"`@rules_dx{label}`", ", ".join(f"`{name}`" for name in names)]
            for label, names in files.items()
        ],
    )


def name_table(upstream: Upstream, files: Mapping[str, list[str]]) -> str:
    """Render one row per upstream rule, or fail when a dx rule is not public."""
    rows = [
        (load, rule, label, name)
        for load, targets in upstream.items()
        for label, renamed in targets.items()
        for rule, name in renamed.items()
    ]
    stale = [
        f"@rules_dx{label} does not export {name}, the dx name of {rule}"
        for _, rule, label, name in rows
        if name not in files.get(label, ())
    ]
    if stale:
        raise SystemExit("\n".join(stale))
    return table(
        ["Upstream load", "Upstream rule", "dx load", "dx rule"],
        [
            [f"`{load}`", f"`{rule}`", f"`@rules_dx{label}`", f"`{name}`"]
            for load, rule, label, name in sorted(rows)
        ],
    )


def render(
    labels: Sequence[str], sources: Mapping[str, str], upstream: Upstream
) -> str:
    """Return the page for the public files, their sources and the upstream names."""
    files = exports(
        [label for label in labels if not label.endswith(f":{EXTENSIONS}")], sources
    )
    repositories = {
        label: names
        for label, names in files.items()
        if label.endswith(f":{REPOSITORIES}")
    }
    rules = {
        label: names for label, names in files.items() if label not in repositories
    }
    return PAGE.format(
        rules=file_table(rules, "Rules and macros"),
        repositories=file_table(repositories, "Repository rules"),
        names=name_table(upstream, rules),
    )


def main() -> None:
    """Write the page to the output path."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--public", type=Path, required=True)
    parser.add_argument("--sources", type=Path, required=True)
    parser.add_argument("--upstream", type=Path, required=True)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    page = render(
        args.public.read_text(encoding="utf-8").split(),
        json.loads(args.sources.read_text(encoding="utf-8")),
        json.loads(args.upstream.read_text(encoding="utf-8")),
    )
    args.out.write_text(page, encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
