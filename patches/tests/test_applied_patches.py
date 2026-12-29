"""Tests that every patch is applied and consumers can use their copies."""

import json
import os
import re
from collections.abc import Mapping
from itertools import pairwise
from pathlib import Path
from typing import cast

import upstream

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


def pinned_patches(
    pins: Mapping[str, Mapping[str, Mapping[str, object]]],
) -> list[str]:
    """Return the path in patches/ of each patch that a pinned source names."""
    found: list[str] = []
    for source in (
        *pins.get("archives", {}).values(),
        *pins.get("sources", {}).values(),
        *pins.get("tools", {}).values(),
    ):
        labels = source.get("patches", [])
        assert isinstance(labels, list)
        found += [
            label[len("//patches:") :].replace(":", "/")
            for label in labels
            if label.startswith(("//patches:", "//patches/"))
        ]
    return found


def applied_patches() -> list[str]:
    """Return the path in patches/ of each patch MODULE.bazel or a pinned source applies."""
    module = json.loads(Path(os.environ["MODULE_PATCHES"]).read_text(encoding="utf-8"))
    applied = cast("list[str]", module["applied"])
    for path in os.environ["PINS"].split():
        applied += pinned_patches(json.loads(Path(path).read_text(encoding="utf-8")))
    return applied


def reason(patch_text: str) -> str | None:
    """Return the text of the Why line above the diff, or None when there is none."""
    for line in patch_text.splitlines():
        if line.startswith(("--- ", "diff ")):
            return None
        if line.startswith("Why: ") and line[5:].strip():
            return line[5:].strip()
    return None


def file_changes(patch_text: str) -> list[tuple[str, str]]:
    """Return the old and new path of each file a patch changes, empty for none."""

    def path(line: str) -> str:
        """Return the path in a header line, which only a rename has unprefixed."""
        if line.startswith("rename "):
            return line.split(" ", 2)[2]
        name = line[4:].partition("\t")[0]
        return "" if name == "/dev/null" else name.partition("/")[2]

    return [
        (path(old), path(new))
        for old, new in pairwise(patch_text.splitlines())
        if (old.startswith("--- ") and new.startswith("+++ "))
        or (old.startswith("rename from ") and new.startswith("rename to "))
    ]


def missing_files(
    patch_texts: list[str], dropped: list[str], written: list[str]
) -> list[tuple[int, str]]:
    """Return the index of each patch that needs a dropped file, with the file."""
    present = set(written)
    missing: dict[tuple[int, str], None] = {}
    for index, patch_text in enumerate(patch_texts):
        for old, new in file_changes(patch_text):
            if old not in present and any(
                old == gone or old.startswith(f"{gone}/") for gone in dropped
            ):
                missing[index, old] = None
            if new != old:
                present.add(new)
    return list(missing)


class TestAppliedPatches:
    """Tests for the patches MODULE.bazel and the pinned sources apply."""

    def test_every_patch_directory_is_applied(self) -> None:
        """Check every patch directory is applied."""
        directories = set(os.environ["PATCH_DIRS"].split())
        assert directories, "PATCH_DIRS names no patch directory"
        used = {path.rpartition("/")[0] for path in applied_patches()}
        assert sorted(directories - used) == [], (
            "patches/ directories no MODULE.bazel or pins.json label applies"
        )
        assert sorted(used - directories) == [], (
            "labels into patches/ directories that hold no patch"
        )

    def test_every_module_patch_has_a_reason(self) -> None:
        """Check the header of every patch of a module says why it is applied."""
        found = json.loads(
            Path(os.environ["MODULE_PATCHES"]).read_text(encoding="utf-8")
        )
        patches = Path(os.environ["MODULE_PATCHES"]).parent
        missing = [
            patch
            for entry in found["overrides"] + found["tags"]
            for patch in entry["patches"]
            if reason((patches / patch).read_text(encoding="utf-8")) is None
        ]
        assert missing == [], "add a `Why: <reason>` line above the diff"

    def test_every_patch_file_is_applied(self) -> None:
        """Check MODULE.bazel or a pinned source applies every file in patches/."""
        patches = Path(os.environ["MODULE_PATCHES"]).parent
        files = {
            path.relative_to(patches).as_posix() for path in patches.glob("*/*.patch")
        }
        assert files, "found no patch file"
        assert sorted(files - set(applied_patches())) == [], (
            "patch files that nothing applies; delete them or apply them"
        )

    def test_every_patch_names_its_upstream(self) -> None:
        """Check every patch of the repository has a valid Upstream line."""
        paths = [Path(path) for path in os.environ["REPOSITORY_PATCHES"].split()]
        assert paths, "REPOSITORY_PATCHES names no patch"
        wrong: list[str] = []
        for path in paths:
            value = upstream.header(path.read_text(encoding="utf-8"))
            if value is None:
                wrong.append(f"{path}: no Upstream line above the diff")
                continue
            try:
                upstream.refs(value)
            except ValueError as error:
                wrong.append(f"{path}: {error}")
        assert wrong == []

    def test_reason(self) -> None:
        """Check only a Why line with text above the diff is a reason."""
        diff = "--- a/x\n+++ b/x\n@@ -1 +1 @@\n-old\n+new\n"
        assert reason(f"Upstream: o/r#1\nWhy: Fixes x\n{diff}") == "Fixes x"
        assert reason(f"Why: --- a/x\nUpstream: o/r#1\n{diff}") == "--- a/x"
        assert reason(f"Upstream: o/r#1\n{diff}") is None
        assert reason(f"Upstream: o/r#1\nWhy: \n{diff}") is None
        assert reason(f"diff --git a/x b/x\nWhy: Fixes x\n{diff}") is None

    def test_pinned_patches(self) -> None:
        """Check only the patches in patches/ of a pinned source are found."""
        labels = [
            "//patches:x/a.patch",
            "//patches/y:b.patch",
            "//java/private:c.patch",
        ]
        pins = {"sources": {"x": {"patches": labels}, "y": {"kind": "archive"}}}
        assert pinned_patches(pins) == ["x/a.patch", "y/b.patch"]
        tools = {"tools": {"z": {"patches": ["//patches:z/c.patch"]}}}
        assert pinned_patches(tools) == ["z/c.patch"]
        archives = {"archives": {"w": {"patches": ["//patches:w/d.patch"]}}}
        assert pinned_patches(archives) == ["w/d.patch"]

    def test_no_patch_edits_a_dropped_file(self) -> None:
        """Check no patch edits a file its archive drops."""
        found = json.loads(
            Path(os.environ["MODULE_PATCHES"]).read_text(encoding="utf-8")
        )
        assert found["pruned"], "MODULE.bazel patches no archive that drops files"
        patches = Path(os.environ["MODULE_PATCHES"]).parent
        missing = [
            f"{archive['name']}: {archive['patches'][index]} edits {path}"
            for archive in found["pruned"]
            for index, path in missing_files(
                [
                    (patches / patch).read_text(encoding="utf-8")
                    for patch in archive["patches"]
                ],
                archive["dropped"],
                archive["written"],
            )
        ]
        assert missing == [], (
            "an archive's dropped files are deleted before its patches are applied; "
            "remove these files from the patch or from dropped"
        )

    def test_missing_files(self) -> None:
        """Check which files of a patch are missing."""
        patch = (
            "--- a/lib/x.bzl\n+++ b/lib/x.bzl\n@@ -1 +1 @@\n-old\n+new\n"
            "--- a/docs/y.md\t2026-01-01\n+++ /dev/null\n@@ -1 +0,0 @@\n-old\n"
            "--- /dev/null\n+++ b/docs/z.md\n@@ -0,0 +1 @@\n+new\n"
        )
        assert missing_files([patch], ["docs", "lib/x"], []) == [(0, "docs/y.md")]
        assert missing_files([patch], ["docs", "lib/x.bzl"], ["docs/y.md"]) == [
            (0, "lib/x.bzl")
        ]

    def test_missing_files_renamed(self) -> None:
        """Check a patch that only renames a file needs that file."""
        rename = (
            "diff --git a/docs/y.md b/lib/y.md\nsimilarity index 100%\n"
            "rename from docs/y.md\nrename to lib/y.md\n"
        )
        assert missing_files([rename], ["docs"], []) == [(0, "docs/y.md")]
        assert missing_files([rename], ["lib"], []) == []
        edited = f"{rename}--- a/docs/y.md\n+++ b/lib/y.md\n@@ -1 +1 @@\n-old\n+new\n"
        assert missing_files([edited], ["docs"], []) == [(0, "docs/y.md")]

    def test_missing_files_recreated(self) -> None:
        """Check a patch can edit a dropped file that an earlier patch recreates."""
        edit = "--- a/docs/y.md\n+++ b/docs/y.md\n@@ -1 +1 @@\n-old\n+new\n"
        create = "--- /dev/null\n+++ b/docs/y.md\n@@ -0,0 +1 @@\n+old\n"
        rename = "rename from lib/y.md\nrename to docs/y.md\n"
        assert missing_files([create, edit], ["docs"], []) == []
        assert missing_files([rename, edit], ["docs"], []) == []
        assert missing_files([edit, create], ["docs"], []) == [(0, "docs/y.md")]

    def test_every_applied_patch_is_test_data(self) -> None:
        """Check module_srcs holds every applied patch."""
        patches = Path(os.environ["MODULE_PATCHES"]).parent
        missing = [path for path in applied_patches() if not (patches / path).is_file()]
        assert missing == [], f"module_srcs lacks {missing}"

    def test_consumer_patches_do_not_depend_on_rules_dx(self) -> None:
        """Check consumer patches do not depend on rules dx."""
        module = Path(os.environ["MODULE_PATCHES"])
        overrides = json.loads(module.read_text(encoding="utf-8"))["overrides"]
        paths = [patch for override in overrides for patch in override["patches"]]
        assert paths, "MODULE.bazel overrides no module with a patch"
        found: list[str] = []
        for path in paths:
            found += [
                f"{path}: {text}"
                for text in rules_dx_dependencies(
                    (module.parent / path).read_text(encoding="utf-8")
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
