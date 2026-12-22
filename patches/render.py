"""Renders patches/README.md with the Version column taken from MODULE.bazel."""

import json
import re
import sys
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import Any, NoReturn

_ROW_CELLS = 4


def _file(path: str) -> str:
    """Return the file name of a <module>/<file> patch path."""
    return path.rpartition("/")[2]


def _overrides(found: Mapping[str, Any]) -> dict[str, tuple[str, list[str]]]:
    """Return {module: (version, [patch names])} for each override and patch tag."""
    return {
        entry["name"]: (entry["version"], [_file(path) for path in entry["patches"]])
        for entry in found["overrides"] + found["tags"]
    }


def _fail(message: str) -> NoReturn:
    """Exit with a README consistency error."""
    raise SystemExit(message)


def _render_row(
    line: str,
    known: dict[str, tuple[str, list[str]]],
    deps: dict[str, str],
    listed: dict[str, set[str]],
) -> str:
    """Return one README line with a table row's Version set from MODULE.bazel."""
    cells = line.split(" | ", _ROW_CELLS - 1)
    if (
        len(cells) != _ROW_CELLS
        or not cells[0].startswith("| `")
        or cells[0].startswith("| `---")
    ):
        return line
    module = cells[0][3:].split("`", 1)[0]
    if module not in known and cells[2].strip() == "none" and module in deps:
        known[module] = (deps[module], [])
    if module not in known:
        _fail(f"patches/README.md: {module} has no override in MODULE.bazel")
    version, patches = known[module]
    row = re.findall(r"`([^`]+\.patch)`", cells[2])
    for patch in row:
        if patch not in patches:
            _fail(
                f"patches/README.md: {module} lists {patch}, "
                "which MODULE.bazel does not apply",
            )
    listed.setdefault(module, set()).update(row)
    cells[1] = version
    return " | ".join(cells)


def _check_listed(
    known: dict[str, tuple[str, list[str]]],
    listed: dict[str, set[str]],
) -> None:
    """Fail when MODULE.bazel applies a patch the README table does not list."""
    for module, (_, patches) in known.items():
        for patch in patches:
            if patch not in listed.get(module, ()):
                _fail(
                    f"patches/README.md: {module} does not list {patch}, "
                    "which MODULE.bazel applies",
                )


def _check_sections(found: Mapping[str, Any], readme_text: str) -> None:
    """Fail when an applied patch outside the table is not named in its section."""
    sections: dict[str, str] = {}
    for block in readme_text.split("\n## ")[1:]:
        heading, _, body = block.partition("\n")
        for name in re.findall(r"[\w-]+", heading):
            sections[name] = sections.get(name, "") + body
    entries = found["overrides"] + found["tags"]
    tabled = {path for entry in entries for path in entry["patches"]}
    for path in sorted(set(found["applied"]) - tabled):
        directory, _, patch = path.rpartition("/")
        if f"`{patch}`" not in sections.get(directory, ""):
            _fail(
                f"patches/README.md: no section for {directory} names {patch}, "
                "which MODULE.bazel applies",
            )


def render(found: Mapping[str, Any], readme_text: str) -> str:
    """Return the README with each table row's Version set from MODULE.bazel."""
    known = _overrides(found)
    listed: dict[str, set[str]] = {}
    out = [
        _render_row(line, known, found["deps"], listed)
        for line in readme_text.split("\n")
    ]
    _check_listed(known, listed)
    _check_sections(found, readme_text)
    return "\n".join(out)


def main(argv: Sequence[str]) -> None:
    """Print the README rendered from the module_patches.json and README paths in argv."""
    found = json.loads(Path(argv[1]).read_text(encoding="utf-8"))
    readme_text = Path(argv[2]).read_text(encoding="utf-8")
    sys.stdout.buffer.write(render(found, readme_text).encode("utf-8"))


if __name__ == "__main__":
    main(sys.argv)
