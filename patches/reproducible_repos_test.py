import os
import re
import unittest

import render

AUDITED_MODULES = ["rules_dart", "rules_flutter", "tar.bzl"]
NOT_REPRODUCIBLE = {
    "rules_flutter": {"flutter/private/flutter_source_files.bzl"},
}
UNREPRODUCIBLE_METADATA = re.compile(r"repo_metadata\(\s*reproducible\s*=\s*False")


def read(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


def patch_files():
    found = {}
    for path in os.environ["PATCHES"].split():
        found[tuple(path.split("/")[-2:])] = path
    return found


def files_made_not_reproducible(patch):
    """Files the patch gives a repository rule that is never reproducible."""
    found = set()
    for section in re.split(r"^\+\+\+ b/", patch, flags=re.M)[1:]:
        path, _, body = section.partition("\n")
        added = "\n".join(line[1:] for line in body.splitlines() if line.startswith("+"))
        if UNREPRODUCIBLE_METADATA.search(added):
            found.add(path.split("\t")[0])
    return found


class ReproducibleReposTest(unittest.TestCase):
    def test_patches_keep_repositories_reproducible(self):
        applied = render.overrides(read(os.environ["ROOT_MODULE"]))
        files = patch_files()
        for module in AUDITED_MODULES:
            for patch in applied.get(module, (None, []))[1]:
                with self.subTest(module=module, patch=patch):
                    made = files_made_not_reproducible(read(files[(module, patch)]))
                    self.assertEqual(
                        made - NOT_REPRODUCIBLE.get(module, set()),
                        set(),
                        "keeps a repository out of the remote repo contents cache",
                    )

    def test_detects_a_patch_that_makes_a_repository_not_reproducible(self):
        patch = (
            "--- a/x/y.bzl\n+++ b/x/y.bzl\n@@ -1 +1,3 @@\n"
            "-    return rctx.repo_metadata(reproducible = True)\n"
            "+    return rctx.repo_metadata(\n+        reproducible = False,\n+    )\n"
        )
        self.assertEqual(files_made_not_reproducible(patch), {"x/y.bzl"})
        self.assertEqual(files_made_not_reproducible(patch.replace("False", "True")), set())


if __name__ == "__main__":
    unittest.main()
