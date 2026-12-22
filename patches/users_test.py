"""Tests for users."""

import json
import os
import re
from pathlib import Path

import pytest
import users

OVERRIDES = [
    {
        "name": "foo",
        "opt_in": True,
        "patch_strip": 1,
        "patches": ["foo/a.patch", "foo/b.patch"],
        "version": "2.0",
    },
    {"name": "bar", "patches": ["bar/c.patch"], "version": "3.0"},
    {"name": "baz", "opt_in": True, "patches": [], "version": "1.0"},
]
RULES_DX_LABEL = re.compile(r'["\']@@?rules_dx\+?//')
RULES_DX_DEP = re.compile(r'bazel_dep\([^)]*\bname\s*=\s*["\']rules_dx["\']')


def rules_dx_dependencies(patch_text: str) -> list[str]:
    """Return the added text of each patched file whose module needs rules_dx."""
    files: list[list[str]] = []
    for line in patch_text.splitlines():
        if line.startswith("+++"):
            files.append([])
        elif line.startswith("+") and files:
            files[-1].append(line[1:])
    found: list[str] = []
    for added in files:
        found += [line for line in added if RULES_DX_LABEL.search(line)]
        found += [match.group(0) for match in RULES_DX_DEP.finditer("\n".join(added))]
    return found


class TestUsers:
    """Tests for users."""

    def test_plan_lists_every_patched_module(self) -> None:
        """Check plan lists every patched module."""
        assert users.plan(OVERRIDES, {"foo", "bar"}) == OVERRIDES[:2]

    def test_plan_leaves_out_root_only_patches(self) -> None:
        """Check plan leaves out root only patches."""
        found = users.plan(OVERRIDES, {"foo", "bar"}, {"foo:b.patch"})
        assert found == [OVERRIDES[0] | {"patches": ["foo/a.patch"]}, OVERRIDES[1]]

    def test_root_only_patch_in_another_directory(self) -> None:
        """Check a root only patch is named by its module, not by its directory."""
        overrides = [{"name": "tar.bzl", "patches": ["tar/a.patch"], "version": "1.0"}]
        found = users.plan(overrides, {"tar.bzl"}, {"tar.bzl:a.patch"})
        assert found == [overrides[0] | {"patches": []}]

    def test_stale_root_only_patch(self) -> None:
        """Check stale root only patch."""
        with pytest.raises(SystemExit, match=re.escape("lists foo:gone.patch")):
            users.plan(OVERRIDES, {"foo", "bar"}, {"foo:gone.patch"})

    def test_unlisted_module(self) -> None:
        """Check unlisted module."""
        with pytest.raises(SystemExit, match="patches bar; list it"):
            users.plan(OVERRIDES, {"foo"})

    def test_user_module_without_patches(self) -> None:
        """Check user module without patches."""
        with pytest.raises(SystemExit, match="USER_MODULES lists baz"):
            users.plan(OVERRIDES, {"foo", "bar", "baz"})

    def test_every_patch_directory_is_applied(self) -> None:
        """Check every patch directory is applied."""
        found = json.loads(
            Path(os.environ["MODULE_PATCHES"]).read_text(encoding="utf-8")
        )
        directories = set(os.environ["PATCH_DIRS"].split())
        assert directories, "PATCH_DIRS names no patch directory"
        used = {path.rpartition("/")[0] for path in found["applied"]}
        assert sorted(directories - used) == [], (
            "patches/ directories no MODULE.bazel label applies"
        )
        assert sorted(used - directories) == [], (
            "labels into patches/ directories without a BUILD.bazel"
        )

    def test_consumer_patches_do_not_depend_on_rules_dx(self) -> None:
        """Check consumer patches do not depend on rules dx."""
        paths = os.environ["USER_PATCHES"].split()
        assert paths, "USER_PATCHES names no patch"
        found: list[str] = []
        for path in paths:
            found += [
                f"{path}: {text}"
                for text in rules_dx_dependencies(
                    Path(path).read_text(encoding="utf-8")
                )
            ]
        assert found == [], (
            "a consumer's registry has no rules_dx at the version rules_dx calls "
            "itself; write rules_dx labels as @@//"
        )

    def test_rules_dx_dependencies(self) -> None:
        """Check rules dx dependencies."""

        def found(*added: str) -> list[str]:
            """Return the rules_dx dependencies in a patch adding the lines."""
            return rules_dx_dependencies(
                "--- a/MODULE.bazel\n+++ b/MODULE.bazel\n"
                + "".join(f"+{line}\n" for line in added)
            )

        assert found('bazel_dep(name = "rules_dx", version = "0.0.1")') == [
            'bazel_dep(name = "rules_dx"'
        ]
        assert found("bazel_dep(name = 'rules_dx')") == ["bazel_dep(name = 'rules_dx'"]
        assert found(
            "bazel_dep(", '    name = "rules_dx",', '    version = "0.0.1",', ")"
        ) == ['bazel_dep(\n    name = "rules_dx"']
        assert found('bazel_dep(name = "rules_cc")', 'name = "rules_dx"') == []
        assert found('    actual = "@rules_dx//rust/toolchain:cargo",') == [
            '    actual = "@rules_dx//rust/toolchain:cargo",'
        ]
        assert found('    actual = "@@rules_dx//rust/toolchain:cargo",') == [
            '    actual = "@@rules_dx//rust/toolchain:cargo",'
        ]
        assert found("    actual = '@@rules_dx+//rust/toolchain:cargo',") == [
            "    actual = '@@rules_dx+//rust/toolchain:cargo',"
        ]
        assert found('    actual = "@@//rust/toolchain:cargo",') == []
        assert (
            found(
                '    """The targets that `@rules_dx//dart/private/toolchain` names."""'
            )
            == []
        )
        assert found('        if module.name == "rules_dx":') == []
        assert (
            rules_dx_dependencies(
                '--- a/x\n+++ b/x\n-bazel_dep(name = "rules_dx")\n "@rules_dx//x"\n'
            )
            == []
        )

    def test_bzl_holds_the_planned_modules(self) -> None:
        """Check the .bzl decodes to the planned modules."""
        text = users.bzl(OVERRIDES)
        assert json.loads(text.split('json.decode("""')[1].split('""")')[0]) == (
            OVERRIDES
        )
