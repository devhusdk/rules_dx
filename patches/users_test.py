import os
import re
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
                ("foo", "2.0", 1, [("foo", "a.patch"), ("foo", "b.patch")], False, False),
                ("bar", "3.0", 0, [("bar", "c.patch")], False, False),
            ],
        )

    def test_one_line_override_stays_apart(self):
        module = (
            'single_version_override(module_name = "one", version = "1", patches = ["//patches/one:a.patch"])\n'
            + MODULE
        )
        names = [found[0] for found in users.patched_modules(module)]
        self.assertEqual(names, ["one", "foo", "bar"])

    def test_rules_dx_label(self):
        module = MODULE.replace('"//patches/bar', '"@rules_dx//patches/bar')
        self.assertEqual(users.patched_modules(module)[1][3], [("bar", "c.patch")])

    def test_dev_dependency_marks_opt_in(self):
        module = 'bazel_dep(name = "bar", version = "3.0", dev_dependency = True)\n' + MODULE.replace(
            'bazel_dep(name = "bar", version = "3.0")\n', ""
        )
        self.assertEqual(
            users.plan(module, {"foo", "bar"})[1],
            ("bar", "3.0", 0, True, [("bar", "c.patch")]),
        )

    def test_plan_lists_every_patched_module(self):
        self.assertEqual(
            [found[0] for found in users.plan(MODULE, {"foo", "bar"})],
            ["foo", "bar"],
        )

    def test_plan_leaves_out_root_only_patches(self):
        self.assertEqual(
            users.plan(MODULE, {"foo", "bar"}, {("foo", "b.patch")})[0],
            ("foo", "2.0", 1, False, [("foo", "a.patch")]),
        )

    def test_stale_root_only_patch(self):
        with self.assertRaises(SystemExit):
            users.plan(MODULE, {"foo", "bar"}, {("foo", "gone.patch")})

    def test_unlisted_module(self):
        with self.assertRaises(SystemExit):
            users.plan(MODULE, {"foo"})

    def test_user_module_without_patches(self):
        with self.assertRaises(SystemExit):
            users.plan(MODULE, {"foo", "bar", "baz"})

    def test_patch_cmds(self):
        module = MODULE.replace("    version = \"2.0\",", "    patch_cmds = [\"x\"],\n    version = \"2.0\",")
        with self.assertRaises(SystemExit):
            users.plan(module, {"foo", "bar"})

    def test_every_patch_directory_is_applied(self):
        with open(os.environ["ROOT_BUILD"], encoding="utf-8") as handle:
            build = handle.read()
        with open(os.environ["ROOT_MODULE"], encoding="utf-8") as handle:
            module = handle.read()
        directories = set(re.findall(r'"//patches/([^:"]+):module_srcs"', build))
        self.assertGreater(len(directories), 40)
        used = {package for package, _ in users._LABEL.findall(module)}
        self.assertEqual(sorted(directories - used), [], "patches/ directories no MODULE.bazel label applies")
        self.assertEqual(sorted(used - directories), [], "labels into patches/ directories the root BUILD.bazel does not list")

    def test_consumer_patches_do_not_depend_on_rules_dx(self):
        paths = os.environ["USER_PATCHES"].split()
        self.assertGreater(len(paths), 20)
        found = []
        for path in paths:
            with open(path, encoding="utf-8") as handle:
                found += ["%s: %s" % (path, text) for text in users.rules_dx_dependencies(handle.read())]
        self.assertEqual(found, [], "a consumer's registry has no rules_dx at the version rules_dx calls itself; write rules_dx labels as @@//")

    def test_rules_dx_dependencies(self):
        def found(*added):
            return users.rules_dx_dependencies("--- a/MODULE.bazel\n+++ b/MODULE.bazel\n" + "".join("+%s\n" % line for line in added))

        self.assertEqual(found('bazel_dep(name = "rules_dx", version = "0.0.1")'), ['bazel_dep(name = "rules_dx"'])
        self.assertEqual(found("bazel_dep(name = 'rules_dx')"), ["bazel_dep(name = 'rules_dx'"])
        self.assertEqual(found("bazel_dep(", '    name = "rules_dx",', '    version = "0.0.1",', ")"), ['bazel_dep(\n    name = "rules_dx"'])
        self.assertEqual(found('bazel_dep(name = "rules_cc")', 'name = "rules_dx"'), [])
        self.assertEqual(found('    actual = "@rules_dx//rust/toolchain:cargo",'), ['    actual = "@rules_dx//rust/toolchain:cargo",'])
        self.assertEqual(found('    actual = "@@rules_dx//rust/toolchain:cargo",'), ['    actual = "@@rules_dx//rust/toolchain:cargo",'])
        self.assertEqual(found("    actual = '@@rules_dx+//rust/toolchain:cargo',"), ["    actual = '@@rules_dx+//rust/toolchain:cargo',"])
        self.assertEqual(found('    actual = "@@//rust/toolchain:cargo",'), [])
        self.assertEqual(found('    """The targets that `@rules_dx//dart/private/toolchain` names."""'), [])
        self.assertEqual(found('        if module.name == "rules_dx":'), [])
        self.assertEqual(users.rules_dx_dependencies('--- a/x\n+++ b/x\n-bazel_dep(name = "rules_dx")\n "@rules_dx//x"\n'), [])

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
