"""Tests for the supported surface page."""

import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent))

import supported_surface

SOURCES = {
    "go/defs.bzl": "go_test = _go_test\ngo_library = _go_library\nGoInfo = _G\n",
    "go/bench.bzl": "def go_bench(name):\n    x = name\n\ndef _own():\n    pass\n",
    "go/extensions.bzl": "go = module_extension()\n",
    "go/private.bzl": "go_secret = _go_secret\n",
    "go/repositories.bzl": "go_archive = _go_archive\n",
    "empty/defs.bzl": "EmptyInfo = _EmptyInfo\n",
}
PUBLIC = [
    "//go:defs.bzl",
    "//go:bench.bzl",
    "//go:extensions.bzl",
    "//go:repositories.bzl",
    "//empty:defs.bzl",
]


def rows(page: str, heading: str) -> list[list[str]]:
    """Return the cells of the table body below a heading of the page."""
    section = page.split(f"## {heading}\n", 1)[1].split("\n## ", 1)[0]
    lines = [line for line in section.splitlines() if line.startswith("|")]
    return [[cell.strip(" `") for cell in line.split("|")[1:-1]] for line in lines[2:]]


def test_every_public_file_lists_its_rules_and_macros() -> None:
    """List rules and macros per file, without providers, private names and files."""
    page = supported_surface.render(PUBLIC, SOURCES, {})
    assert rows(page, "Rules and macros") == [
        ["@rules_dx//go:bench.bzl", "go_bench"],
        ["@rules_dx//go:defs.bzl", "go_library`, `go_test"],
    ]


def test_repository_rules_have_their_own_table() -> None:
    """List repository rules apart from the rules a BUILD file loads."""
    page = supported_surface.render(PUBLIC, SOURCES, {})
    assert rows(page, "Repository rules") == [
        ["@rules_dx//go:repositories.bzl", "go_archive"]
    ]


def test_upstream_rules_map_to_their_dx_rule() -> None:
    """Show one row per upstream rule."""
    upstream = {"@rules_go//go:def.bzl": {"//go:defs.bzl": {"go_test": "go_test"}}}
    page = supported_surface.render(PUBLIC, SOURCES, upstream)
    assert rows(page, "Rule names") == [
        ["@rules_go//go:def.bzl", "go_test", "@rules_dx//go:defs.bzl", "go_test"]
    ]


def test_upstream_rule_without_a_public_dx_rule_fails() -> None:
    """Name the dx rule that the public file does not export."""
    upstream = {"@rules_go//go:def.bzl": {"//go:defs.bzl": {"go_test": "go_gone"}}}
    with pytest.raises(SystemExit, match="go_gone"):
        supported_surface.render(PUBLIC, SOURCES, upstream)
