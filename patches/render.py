"""Renders patches/README.md with the Version column taken from MODULE.bazel."""

import re
import sys
from collections.abc import Sequence
from pathlib import Path
from typing import NoReturn

_OVERRIDE = re.compile(r"(?:^|\n)[a-z_]+_override\((.*?)\n?\)(?=\n|$)", re.DOTALL)
_DEP = re.compile(r'bazel_dep\(name = "([^"]+)", version = "([^"]+)"')
_PATCH = re.compile(r'"(?:@rules_dx)?//patches/[^:"]+:([^"]+\.patch)"')
_LABEL = re.compile(r'"(?:@rules_dx)?//patches/([^:"]+):([^"]+\.patch)"')
_EXTENSION = re.compile(r'\n(\w+) = use_extension\("@([\w-]+)//')
_PATCH_TAG = re.compile(r"\n(\w+)\.patch\((.*?)\n\)", re.DOTALL)
_LIST = re.compile(r"(?:^|\n)(\w+) = (\[.*?\n?\])(?=\n|$)", re.DOTALL)
_BOUND_PATCHES = re.compile(r"\bpatches = (\w+)")
_ROW_CELLS = 4


def _patch_blocks(module_text: str) -> list[tuple[str, str | None, str]]:
    """Return (module, pinned version or None, body) for each override and patch tag."""
    deps = dict(_DEP.findall(module_text))
    lists = dict(_LIST.findall(module_text))
    blocks: list[tuple[str, str | None, str]] = []
    for found in _OVERRIDE.findall(module_text):
        body = _BOUND_PATCHES.sub(
            lambda bound: f"patches = {lists.get(bound.group(1), bound.group(1))}",
            found,
        )
        name = re.search(r'module_name = "([^"]+)"', body)
        version = re.search(r'version = "([^"]+)"', body)
        if name:
            pinned = version.group(1) if version else deps.get(name.group(1))
            blocks.append((name.group(1), pinned, body))
    hosts = dict(_EXTENSION.findall(module_text))
    for module, body in _PATCH_TAG.findall(module_text):
        blocks.append((module, deps.get(hosts.get(module, "")), body))
    return blocks


def overrides(module_text: str) -> dict[str, tuple[str, list[str]]]:
    """Return {module: (version, [patch names])} for each override and patch tag."""
    return {
        module: (pinned, _PATCH.findall(body))
        for module, pinned, body in _patch_blocks(module_text)
        if pinned is not None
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


def _check_sections(
    module_text: str,
    readme_text: str,
    known: dict[str, tuple[str, list[str]]],
) -> None:
    """Fail when an applied patch outside the table is not named in its section."""
    sections: dict[str, str] = {}
    for block in readme_text.split("\n## ")[1:]:
        heading, _, body = block.partition("\n")
        for name in re.findall(r"[\w-]+", heading):
            sections[name] = sections.get(name, "") + body
    tabled = set()
    for module, _, body in _patch_blocks(module_text):
        if module in known:
            tabled.update(_LABEL.findall(body))
    for directory, patch in sorted(set(_LABEL.findall(module_text))):
        if (directory, patch) in tabled:
            continue
        if f"`{patch}`" not in sections.get(directory, ""):
            _fail(
                f"patches/README.md: no section for {directory} names {patch}, "
                "which MODULE.bazel applies",
            )


def render(module_text: str, readme_text: str) -> str:
    """Return the README with each table row's Version set from MODULE.bazel."""
    known = overrides(module_text)
    deps = dict(_DEP.findall(module_text))
    listed: dict[str, set[str]] = {}
    out = [_render_row(line, known, deps, listed) for line in readme_text.split("\n")]
    _check_listed(known, listed)
    _check_sections(module_text, readme_text, known)
    return "\n".join(out)


def main(argv: Sequence[str]) -> None:
    """Print the README rendered from the MODULE.bazel and README paths in argv."""
    module_text = Path(argv[1]).read_text(encoding="utf-8")
    readme_text = Path(argv[2]).read_text(encoding="utf-8")
    sys.stdout.buffer.write(render(module_text, readme_text).encode("utf-8"))


if __name__ == "__main__":
    main(sys.argv)
