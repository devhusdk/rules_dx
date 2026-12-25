"""Tests that no patch keeps a repository out of the remote repo contents cache."""

import json
import os
import re
from pathlib import Path

UNREPRODUCIBLE_METADATA = re.compile(r"repo_metadata\(\s*reproducible\s*=\s*False")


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
        module = Path(os.environ["MODULE_PATCHES"])
        applied = json.loads(module.read_text(encoding="utf-8"))["applied"]
        assert applied, "MODULE.bazel applies no patch"
        made = {
            path: files
            for path in applied
            if (
                files := files_made_not_reproducible(
                    (module.parent / path).read_text(encoding="utf-8")
                )
            )
        }
        assert made == {}

    def test_detects_a_patch_that_makes_a_repository_not_reproducible(self) -> None:
        """Check detects a patch that makes a repository not reproducible."""
        patch = (
            "--- a/x/y.bzl\n+++ b/x/y.bzl\n@@ -1 +1,3 @@\n"
            "-    return rctx.repo_metadata(reproducible = True)\n"
            "+    return rctx.repo_metadata(\n+        reproducible = False,\n+    )\n"
        )
        assert files_made_not_reproducible(patch) == {"x/y.bzl"}
        assert files_made_not_reproducible(patch.replace("False", "True")) == set()
