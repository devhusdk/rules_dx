# Copyright 2026 devhusdk
"""Embed example files into docs pages.

A line `<!-- snippet: PATH -->` is followed by a fenced block holding PATH,
indented to the marker. Run with no arguments to rewrite the pages, or with
`--check` to fail when a page differs.
"""

import os
import re
import sys
from pathlib import Path

PAGES = ["docs/github-ci.md"]
MARKER = re.compile(
    r"^( *)<!-- snippet: (\S+) -->\n( *)```(\w*)\n.*?^\3```\n", re.MULTILINE | re.DOTALL
)


def render(text: str, root: Path) -> str:
    """Return text with every snippet block refreshed from files under root."""

    def block(match: re.Match[str]) -> str:
        indent, path, _, lang = match.groups()
        body = (root / path).read_text()
        lines = "".join(
            indent + line if line.strip() else line
            for line in body.splitlines(keepends=True)
        )
        return (
            f"{indent}<!-- snippet: {path} -->\n{indent}```{lang}\n{lines}{indent}```\n"
        )

    return MARKER.sub(block, text)


def main() -> None:
    """Rewrite or check the pages that embed snippets."""
    check = "--check" in sys.argv[1:]
    if check:
        root = Path(os.environ["TEST_SRCDIR"]) / os.environ["TEST_WORKSPACE"]
    else:
        root = Path(os.environ["BUILD_WORKSPACE_DIRECTORY"])
    stale = []
    for page in PAGES:
        path = root / page
        text = path.read_text()
        fresh = render(text, root)
        if fresh == text:
            continue
        stale.append(page)
        if not check:
            path.write_text(fresh)
    if check and stale:
        sys.exit(
            "{} out of date; run bazel run //tools/docs/snippets:update".format(
                ", ".join(stale)
            )
        )


if __name__ == "__main__":
    main()
