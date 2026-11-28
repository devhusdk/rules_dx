import unittest

import users

MODULE = """
bazel_dep(name = "bar", version = "3.0")

single_version_override(
    module_name = "foo",
    patch_strip = 1,
    patches = [
        "//patches/foo:a.patch",
        "//patches/foo:b.patch",
    ],
    version = "2.0",
)

single_version_override(
    module_name = "bar",
    patches = ["//patches/bar:c.patch"],
)

single_version_override(
    module_name = "baz",
    version = "1.0",
)
"""


class UsersTest(unittest.TestCase):
    def test_patched_modules(self):
        self.assertEqual(
            users.patched_modules(MODULE),
            [
                ("foo", "2.0", 1, [("foo", "a.patch"), ("foo", "b.patch")], False),
                ("bar", "3.0", 0, [("bar", "c.patch")], False),
            ],
        )

    def test_plan_drops_root_only(self):
        self.assertEqual(
            users.plan(MODULE, {"foo"}, set(), {"bar"}, {"foo/b.patch"}),
            [("foo", "2.0", 1, False, [("foo", "a.patch")])],
        )

    def test_plan_marks_opt_in(self):
        self.assertEqual(
            users.plan(MODULE, {"foo", "bar"}, {"bar"}, set(), set())[1],
            ("bar", "3.0", 0, True, [("bar", "c.patch")]),
        )

    def test_unlisted_module(self):
        with self.assertRaises(SystemExit):
            users.plan(MODULE, {"foo"}, set(), set(), set())

    def test_user_module_without_patches_gives_nothing(self):
        self.assertEqual(
            [row[0] for row in users.plan(MODULE, {"foo", "bar", "baz"}, set(), set(), set())],
            ["foo", "bar"],
        )

    def test_user_module_whose_last_patch_is_dropped_gives_nothing(self):
        module = MODULE.replace('    patches = ["//patches/bar:c.patch"],\n', "")
        self.assertEqual(
            [row[0] for row in users.plan(module, {"foo", "bar"}, set(), set(), set())],
            ["foo"],
        )

    def test_root_only_patch_not_applied_is_ignored(self):
        self.assertEqual(
            users.plan(MODULE, {"foo", "bar"}, set(), set(), {"foo/z.patch"}),
            users.plan(MODULE, {"foo", "bar"}, set(), set(), set()),
        )

    def test_patch_cmds(self):
        module = MODULE.replace("    version = \"2.0\",", "    patch_cmds = [\"x\"],\n    version = \"2.0\",")
        with self.assertRaises(SystemExit):
            users.plan(module, {"foo", "bar"}, set(), set(), set())

    def test_rust(self):
        text = users.rust(
            [("foo", "2.0", 1, False, [("foo", "a.patch")])],
            "copies",
            "1.0",
            ["linux_amd64,go.tgz,abc"],
        )
        self.assertIn(
            'Module { name: "foo", version: "2.0", patch_strip: 1, opt_in: false, patches: &[Patch { file: "a.patch", text: include_str!("copies/foo/a.patch") }] }',
            text,
        )
        self.assertIn('("linux_amd64", "go.tgz", "abc")', text)
        self.assertNotIn("//", text)


if __name__ == "__main__":
    unittest.main()
