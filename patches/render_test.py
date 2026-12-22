"""Tests for render."""

import re
from typing import Any

import pytest
import render

FOO = {"name": "foo", "patches": ["foo/a.patch"], "version": "2.0"}

README = (
    "text\n\n| Module | Version | Patches | Why |\n"
    "| --- | --- | --- | --- |\n| `foo` | 1.0 | `a.patch` | Because |\n"
)


RENDERED = README.replace("| 1.0 |", "| 2.0 |")


def module(*overrides: dict[str, Any], **other: object) -> dict[str, Any]:
    """Return the patch data of a MODULE.bazel with the overrides."""
    found: dict[str, Any] = {
        "applied": [],
        "deps": {},
        "overrides": list(overrides),
        "tags": [],
    } | other
    entries = found["overrides"] + found["tags"]
    listed = [path for entry in entries for path in entry["patches"]]
    return found | {"applied": sorted(listed + found["applied"])}


class TestRender:
    """Tests for render."""

    def test_sets_version_and_keeps_the_rest(self) -> None:
        """Check only the Version cell of the row changes."""
        assert render.render(module(FOO), README) == RENDERED

    def test_unknown_module(self) -> None:
        """Check unknown module."""
        with pytest.raises(
            SystemExit, match=re.escape("foo has no override in MODULE.bazel")
        ):
            render.render(module(), README)

    def test_unknown_patch(self) -> None:
        """Check unknown patch."""
        with pytest.raises(
            SystemExit,
            match=re.escape("foo lists a.patch, which MODULE.bazel does not apply"),
        ):
            render.render(module(FOO | {"patches": ["foo/b.patch"]}), README)

    def test_unlisted_patch(self) -> None:
        """Check unlisted patch."""
        found = module(FOO | {"patches": ["foo/a.patch", "foo/b.patch"]})
        with pytest.raises(
            SystemExit,
            match=re.escape("foo does not list b.patch, which MODULE.bazel applies"),
        ):
            render.render(found, README)

    def test_unlisted_module(self) -> None:
        """Check unlisted module."""
        with pytest.raises(
            SystemExit,
            match=re.escape("bar does not list a.patch, which MODULE.bazel applies"),
        ):
            render.render(module(FOO, FOO | {"name": "bar"}), README)

    def test_patches_across_rows(self) -> None:
        """Check patches across rows."""
        readme = README + "| `foo` | 1.0 | `b.patch` | Other |\n"
        found = module(FOO | {"patches": ["foo/a.patch", "foo/b.patch"]})
        assert render.render(found, readme) == readme.replace("| 1.0 |", "| 2.0 |")

    def test_repo_rule_patch_unlisted(self) -> None:
        """Check repo rule patch unlisted."""
        with pytest.raises(
            SystemExit,
            match=re.escape(
                "no section for bar names x.patch, which MODULE.bazel applies"
            ),
        ):
            render.render(module(FOO, applied=["bar/x.patch"]), README)

    def test_repo_rule_patch_listed(self) -> None:
        """Check repo rule patch listed."""
        section = "\n## bar\n\nPatches `x.patch`.\n"
        found = module(FOO, applied=["bar/x.patch"])
        assert render.render(found, README + section) == RENDERED + section

    def test_repo_rule_patch_in_other_section(self) -> None:
        """Check repo rule patch in other section."""
        readme = README + "\n## baz\n\nPatches `x.patch`.\n"
        with pytest.raises(
            SystemExit,
            match=re.escape(
                "no section for bar names x.patch, which MODULE.bazel applies"
            ),
        ):
            render.render(module(FOO, applied=["bar/x.patch"]), readme)

    def test_override_patch_in_other_directory(self) -> None:
        """Check override patch in other directory."""
        found = module(FOO | {"patches": ["qux/a.patch"]})
        assert render.render(found, README) == RENDERED

    def test_unpatched_dep_row(self) -> None:
        """Check unpatched dep row."""
        readme = README + "| `bar` | 1.0 | none | Newer |\n"
        assert render.render(module(FOO, deps={"bar": "3.1"}), readme) == (
            RENDERED + "| `bar` | 3.1 | none | Newer |\n"
        )

    def test_unpatched_row_without_dep(self) -> None:
        """Check unpatched row without dep."""
        with pytest.raises(
            SystemExit, match=re.escape("bar has no override in MODULE.bazel")
        ):
            render.render(module(FOO), README + "| `bar` | 1.0 | none | Newer |\n")

    def test_extension_patch_tag(self) -> None:
        """Check a patch tag sets the Version like an override."""
        assert render.render(module(tags=[FOO]), README) == RENDERED

    def test_extension_patch_tag_unlisted(self) -> None:
        """Check a patch tag patch missing from the table fails."""
        found = module(tags=[FOO | {"patches": ["foo/a.patch", "foo/b.patch"]}])
        with pytest.raises(
            SystemExit,
            match=re.escape("foo does not list b.patch, which MODULE.bazel applies"),
        ):
            render.render(found, README)
