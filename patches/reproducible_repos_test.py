"""Tests for reproducible repos."""

import json
import os
import re
from pathlib import Path

AUDITED_MODULES = [
    "bazel_linux_packages",
    "gcc_toolchain",
    "rules_dart",
    "rules_flutter",
    "rules_scala",
    "tar.bzl",
]
NOT_REPRODUCIBLE = {
    "rules_flutter": {"flutter/private/flutter_source_files.bzl"},
}
UNREPRODUCIBLE_METADATA = re.compile(r"repo_metadata\(\s*reproducible\s*=\s*False")


def read(path: str) -> str:
    """Return the text of the file."""
    return Path(path).read_text(encoding="utf-8")


def audited_patches() -> set[tuple[str, str]]:
    """Return (module, patch) for each patch MODULE.bazel applies to an audited module."""
    found = json.loads(read(os.environ["MODULE_PATCHES"]))
    return {
        (module, patch)
        for module, _, patch in (path.rpartition("/") for path in found["applied"])
        if module in AUDITED_MODULES
    }


def patch_files() -> dict[tuple[str, ...], str]:
    """Return the patch paths in PATCHES keyed by their last two components."""
    found: dict[tuple[str, ...], str] = {}
    for path in os.environ["PATCHES"].split():
        found[tuple(path.split("/")[-2:])] = path
    return found


def files_made_not_reproducible(patch: str) -> set[str]:
    """Return the files the patch gives a repository rule that is never reproducible."""
    found: set[str] = set()
    for section in re.split(r"^\+\+\+ b/", patch, flags=re.MULTILINE)[1:]:
        path, _, body = section.partition("\n")
        added = "\n".join(
            line[1:] for line in body.splitlines() if line.startswith("+")
        )
        if UNREPRODUCIBLE_METADATA.search(added):
            found.add(path.split("\t")[0])
    return found


class TestReproducibleRepos:
    """Tests for reproducible repos."""

    def test_patches_keep_repositories_reproducible(self) -> None:
        """Check patches keep repositories reproducible."""
        files = patch_files()
        for module, patch in sorted(audited_patches()):
            assert (module, patch) in files, (
                f"{module} {patch} is applied but //patches/{module}:patches is not in PATCHES"
            )
            made = files_made_not_reproducible(read(files[(module, patch)]))
            assert made - NOT_REPRODUCIBLE.get(module, set()) == set(), (
                f"{module} {patch} keeps a repository out of the remote repo contents cache"
            )

    def test_audits_the_patches_of_an_archive(self) -> None:
        """Check a patch applied through dx_pins.archive is audited."""
        assert ("rules_scala", "reproducible_jvm_import.patch") in audited_patches()

    def test_detects_a_patch_that_makes_a_repository_not_reproducible(self) -> None:
        """Check detects a patch that makes a repository not reproducible."""
        patch = (
            "--- a/x/y.bzl\n+++ b/x/y.bzl\n@@ -1 +1,3 @@\n"
            "-    return rctx.repo_metadata(reproducible = True)\n"
            "+    return rctx.repo_metadata(\n+        reproducible = False,\n+    )\n"
        )
        assert files_made_not_reproducible(patch) == {"x/y.bzl"}
        assert files_made_not_reproducible(patch.replace("False", "True")) == set()
