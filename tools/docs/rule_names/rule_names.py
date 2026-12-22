"""Keep the Rule names table in docs/cli/commands/README.md in step with the rules."""

import json
import os
import re
import sys
import tempfile
from pathlib import Path

DOC = "docs/cli/commands/README.md"
EXPORT = re.compile(r"^(?:def (?=\w+\()|(?=\w+ = ))([a-z]\w*)", re.MULTILINE)
EXTENSION_FILES = ("extensions.bzl", "repositories.bzl")
_MANIFEST_ESCAPE = re.compile(r"\\([snb])")
_UNESCAPED = {"s": " ", "n": "\n", "b": "\\"}
HEADER = (
    "| Upstream load | Upstream rule | dx load | dx rule |\n| --- | --- | --- | --- |\n"
)


def manifest_entry(line: str) -> tuple[str, str]:
    """Return the key and target of one runfiles manifest line, unescaped."""
    body = line.rstrip("\n")
    if not body.startswith(" "):
        key, _, value = body.partition(" ")
        return key, value
    key, _, value = body[1:].partition(" ")
    return _unescape(key), _unescape(value)


def _unescape(text: str) -> str:
    """Undo the backslash escapes of an escaped manifest line."""
    return _MANIFEST_ESCAPE.sub(lambda found: _UNESCAPED[found.group(1)], text)


def runfile(key: str) -> Path:
    """Return the path of the runfile key."""
    manifest = os.environ.get("RUNFILES_MANIFEST_FILE")
    if manifest is not None and Path(manifest).is_file():
        with Path(manifest).open(encoding="utf-8") as handle:
            for line in handle:
                name, value = manifest_entry(line)
                if name == key:
                    return Path(value)
    return Path(os.environ["TEST_SRCDIR"]) / key


def snapshot_root() -> Path:
    """Write the declared source snapshots into a scratch tree and return its root."""
    root = Path(tempfile.mkdtemp())
    for variable in ("DX_SOURCES_JSON", "DX_FILES_JSON"):
        files = json.loads(runfile(os.environ[variable]).read_text(encoding="utf-8"))
        for rel, text in files.items():
            path = root / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8", newline="\n")
    return root


def exports(root: Path) -> dict[str, list[str]]:
    """Return the rules and macros of every language keyed by the exporting load."""
    found: dict[str, list[str]] = {}
    for lang in sorted(child.name for child in root.iterdir()):
        if (
            lang.startswith((".", "bazel-"))
            or not (root / lang / "lang.json").is_file()
        ):
            continue
        for bzl in sorted((root / lang).glob("*.bzl")):
            exported = sorted(set(EXPORT.findall(bzl.read_text(encoding="utf-8"))))
            if exported and not bzl.name.endswith(EXTENSION_FILES):
                found[f"@rules_dx//{lang}:{bzl.name}"] = exported
    return found


def split_table(text: str) -> tuple[int, int]:
    """Return the start and end offsets of the table body in text."""
    start = text.index(HEADER) + len(HEADER)
    end = text.index("\n\n", start) + 1
    return start, end


def cells(row: str) -> list[str]:
    """Split a Markdown table row into stripped cells."""
    return [c.strip() for c in row.strip().strip("|").split("|")]


def names(cell: str) -> list[str]:
    """Return the backticked names in a table cell."""
    return [str(name) for name in re.findall(r"`([^`]+)`", cell)]


def render(text: str, root: Path) -> str:
    """Return text with the generated rows of the Rule names table refreshed."""
    start, end = split_table(text)
    curated: list[str] = []
    covered: dict[str, set[str]] = {}
    for row in text[start:end].splitlines():
        upstream_load, _upstream, load, rule = cells(row)
        if not upstream_load:
            continue
        curated.append(row)
        covered.setdefault(load.strip("`"), set()).update(names(rule))
    generated = []
    for load, exported in exports(root).items():
        generated.extend(
            f"|  |  | `{load}` | `{n}` |"
            for n in exported
            if n not in covered.get(load, ())
        )
    rows = "\n".join(curated + generated) + "\n"
    return text[:start] + rows + text[end:]


def main() -> int:
    """Check or regenerate the Rule names table and return the exit code."""
    root = Path.cwd()
    if "BUILD_WORKSPACE_DIRECTORY" in os.environ:
        root = Path(os.environ["BUILD_WORKSPACE_DIRECTORY"])
    elif "DX_SOURCES_JSON" in os.environ:
        root = snapshot_root()
    doc = root / DOC
    text = doc.read_text(encoding="utf-8")
    want = render(text, root)
    if "--write" in sys.argv:
        doc.write_text(want, encoding="utf-8", newline="\n")
        return 0
    if want != text:
        sys.stderr.write(
            f"{DOC} is out of date with the rules the languages export; run: "
            "bazel run //tools/docs/rule_names:rule_names_bin -- --write\n"
        )
        return 1
    sys.stdout.write("Rule names table covers every rule the languages export\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
