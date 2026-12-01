import os
import unittest


def read(var):
    with open(os.environ[var], encoding="utf-8") as f:
        return f.read()


def block(lines, name):
    start = lines.index(name + " = {")
    end = start
    while lines[end] != "}":
        end += 1
    return lines[start : end + 1]


def added_file(patch, path):
    """Lines the patch adds as the new file `path`."""
    section = patch.split("+++ b/" + path + "\n", 1)[1].split("\ndiff --git ", 1)[0]
    return [line[1:] for line in section.splitlines() if line.startswith("+")]


class ShippedIndexTest(unittest.TestCase):
    def setUp(self):
        self.source = read("TOOLCHAIN_INDEXES").splitlines()

    def check(self, var, path, name):
        patch = read(var)
        self.assertEqual(
            block(added_file(patch, path), name),
            block(self.source, name),
            "regenerate the patch's new file from core/modules/toolchain_indexes.bzl",
        )
        self.assertNotIn("@@//", patch, "a consumer resolves @@// to itself")

    def test_go_index_matches_source(self):
        self.check("GO_PATCH", "go/private/pinned_sdk_index.bzl", "GO_SDK_INDEX")

    def test_pbs_index_matches_source(self):
        self.check("PY_PATCH", "py/private/interpreter/pinned_pbs_index.bzl", "PBS_INDEX")


if __name__ == "__main__":
    unittest.main()
