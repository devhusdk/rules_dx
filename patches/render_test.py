"""Tests for render."""

import unittest

import pytest
import render

MODULE = """
single_version_override(
    module_name = "foo",
    patch_strip = 1,
    patches = ["//patches/foo:a.patch"],
    version = "2.0",
)
"""

README = (
    "text\n\n| Module | Version | Patches | Why |\n"
    "| --- | --- | --- | --- |\n| `foo` | 1.0 | `a.patch` | Because |\n"
)


class RenderTest(unittest.TestCase):
    """Tests for render."""

    def test_sets_version(self) -> None:
        """Check sets version."""
        assert "| `foo` | 2.0 | `a.patch` | Because |" in render.render(MODULE, README)

    def test_header_untouched(self) -> None:
        """Check header untouched."""
        assert "| Module | Version | Patches | Why |" in render.render(MODULE, README)

    def test_one_line_override(self) -> None:
        """Check one line override."""
        module = (
            'single_version_override(module_name = "foo", version = "2.0", '
            'patches = ["//patches/foo:a.patch"])\n'
            'bazel_dep(name = "x", version = "1")\n'
        )
        assert "| `foo` | 2.0 |" in render.render(module, README)

    def test_rules_dx_label(self) -> None:
        """Check rules dx label."""
        module = MODULE.replace('"//patches', '"@rules_dx//patches')
        assert "| `foo` | 2.0 |" in render.render(module, README)

    def test_unknown_module(self) -> None:
        """Check unknown module."""
        with pytest.raises(SystemExit):
            render.render("", README)

    def test_unknown_patch(self) -> None:
        """Check unknown patch."""
        with pytest.raises(SystemExit):
            render.render(MODULE.replace("a.patch", "b.patch"), README)

    def test_unlisted_patch(self) -> None:
        """Check unlisted patch."""
        with pytest.raises(SystemExit):
            render.render(
                MODULE.replace(
                    '["//patches/foo:a.patch"]',
                    '["//patches/foo:a.patch", "//patches/foo:b.patch"]',
                ),
                README,
            )

    def test_unlisted_module(self) -> None:
        """Check unlisted module."""
        module = MODULE + MODULE.replace("foo", "bar")
        with pytest.raises(SystemExit):
            render.render(module, README)

    def test_patches_across_rows(self) -> None:
        """Check patches across rows."""
        readme = README + "| `foo` | 1.0 | `b.patch` | Other |\n"
        module = MODULE.replace(
            '["//patches/foo:a.patch"]',
            '["//patches/foo:a.patch", "//patches/foo:b.patch"]',
        )
        assert "| `foo` | 2.0 | `b.patch` | Other |" in render.render(module, readme)

    def test_repo_rule_patch_unlisted(self) -> None:
        """Check repo rule patch unlisted."""
        module = (
            MODULE + 'dx_pins.archive(\n    name = "bar",\n'
            '    patches = ["//patches/bar:x.patch"],\n)\n'
        )
        with pytest.raises(SystemExit):
            render.render(module, README)

    def test_repo_rule_patch_listed(self) -> None:
        """Check repo rule patch listed."""
        module = (
            MODULE + 'dx_pins.archive(\n    name = "bar",\n'
            '    patches = ["//patches/bar:x.patch"],\n)\n'
        )
        readme = README + "\n## bar\n\nPatches `x.patch`.\n"
        assert "## bar" in render.render(module, readme)

    def test_repo_rule_patch_in_other_section(self) -> None:
        """Check repo rule patch in other section."""
        module = (
            MODULE + 'dx_pins.archive(\n    name = "bar",\n'
            '    patches = ["//patches/bar:x.patch"],\n)\n'
        )
        readme = README + "\n## baz\n\nPatches `x.patch`.\n"
        with pytest.raises(SystemExit):
            render.render(module, readme)

    def test_override_patch_in_other_directory(self) -> None:
        """Check override patch in other directory."""
        module = MODULE.replace('"//patches/foo:a.patch"', '"//patches/qux:a.patch"')
        assert "| `foo` | 2.0 | `a.patch` |" in render.render(module, README)

    def test_unpatched_dep_row(self) -> None:
        """Check unpatched dep row."""
        module = MODULE + 'bazel_dep(name = "bar", version = "3.1")\n'
        readme = README + "| `bar` | 1.0 | none | Newer |\n"
        assert "| `bar` | 3.1 | none | Newer |" in render.render(module, readme)

    def test_unpatched_row_without_dep(self) -> None:
        """Check unpatched row without dep."""
        with pytest.raises(SystemExit):
            render.render(MODULE, README + "| `bar` | 1.0 | none | Newer |\n")

    def test_extension_patch_tag(self) -> None:
        """Check a patch tag takes the version of the module hosting its extension."""
        module = (
            'bazel_dep(name = "host", version = "0.3")\n'
            'foo = use_extension("@host//:foo.bzl", "foo")\n'
            'foo.patch(\n    patches = ["//patches/foo:a.patch"],\n    strip = 1,\n)\n'
        )
        assert "| `foo` | 0.3 | `a.patch` |" in render.render(module, README)

    def test_extension_patch_tag_unlisted(self) -> None:
        """Check a patch tag patch missing from the table fails."""
        module = (
            'bazel_dep(name = "host", version = "0.3")\n'
            'foo = use_extension("@host//:foo.bzl", "foo")\n'
            'foo.patch(\n    patches = ["//patches/foo:a.patch", "//patches/foo:b.patch"],\n)\n'
        )
        with pytest.raises(SystemExit):
            render.render(module, README)


if __name__ == "__main__":
    unittest.main()
