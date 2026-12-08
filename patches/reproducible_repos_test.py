"""Tests for reproducible repos."""

import os
import re
import unittest
from pathlib import Path

import render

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
ARCHIVE = re.compile(r'dx_pins\.archive\(\s*name = "([^"]+)",(.*?)\n\)', re.DOTALL)
UNREPRODUCIBLE_METADATA = re.compile(r"repo_metadata\(\s*reproducible\s*=\s*False")


def read(path: str) -> str:
    """Return the text of the file."""
    return Path(path).read_text(encoding="utf-8")


def archive_patches(module_text: str) -> dict[str, tuple[str, list[str]]]:
    """Return {module: ("", [patch names])} for each dx_pins.archive that has patches."""
    found: dict[str, tuple[str, list[str]]] = {}
    for name, body in ARCHIVE.findall(module_text):
        names = re.findall(r'"//patches/[^:"]+:([^"]+\.patch)"', body)
        if names:
            found[name] = ("", names)
    return found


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


class ReproducibleReposTest(unittest.TestCase):
    """Tests for reproducible repos."""

    def test_patches_keep_repositories_reproducible(self) -> None:
        """Check patches keep repositories reproducible."""
        root = read(os.environ["ROOT_MODULE"])
        applied = {**archive_patches(root), **render.overrides(root)}
        files = patch_files()
        for module in AUDITED_MODULES:
            for patch in applied.get(module, (None, []))[1]:
                with self.subTest(module=module, patch=patch):
                    made = files_made_not_reproducible(read(files[(module, patch)]))
                    assert made - NOT_REPRODUCIBLE.get(module, set()) == set(), (
                        "keeps a repository out of the remote repo contents cache"
                    )

    def test_audits_the_patches_of_an_archive(self) -> None:
        """Check audits the patches of an archive."""
        root = read(os.environ["ROOT_MODULE"])
        assert "reproducible_jvm_import.patch" in archive_patches(root)["rules_scala"][1]

    def test_detects_a_patch_that_makes_a_repository_not_reproducible(self) -> None:
        """Check detects a patch that makes a repository not reproducible."""
        patch = (
            "--- a/x/y.bzl\n+++ b/x/y.bzl\n@@ -1 +1,3 @@\n"
            "-    return rctx.repo_metadata(reproducible = True)\n"
            "+    return rctx.repo_metadata(\n+        reproducible = False,\n+    )\n"
        )
        assert files_made_not_reproducible(patch) == {"x/y.bzl"}
        assert files_made_not_reproducible(patch.replace("False", "True")) == set()


if __name__ == "__main__":
    unittest.main()
