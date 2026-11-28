import unittest

import render

MODULE = """
single_version_override(
    module_name = "foo",
    patch_strip = 1,
    patches = ["//patches/foo:a.patch"],
    version = "2.0",
)
"""

README = "text\n\n| Module | Version | Patches | Why |\n| --- | --- | --- | --- |\n| `foo` | 1.0 | `a.patch` | Because |\n"


class RenderTest(unittest.TestCase):
    def test_sets_version(self):
        self.assertIn(
            "| `foo` | 2.0 | `a.patch` | Because |",
            render.render(MODULE, README),
        )

    def test_header_untouched(self):
        self.assertIn(
            "| Module | Version | Patches | Why |", render.render(MODULE, README)
        )

    def test_root_only_row(self):
        readme = README.replace("| Because", "| Root only. Because")
        self.assertIn("Root only. Because", render.render(MODULE, readme, {"foo"}))

    def test_root_only_patch(self):
        readme = README.replace("| Because", "| Root only. Because")
        self.assertIn(
            "Root only. Because", render.render(MODULE, readme, {"foo/a.patch"})
        )

    def test_root_only_row_that_consumers_get(self):
        with self.assertRaises(SystemExit):
            render.render(MODULE, README.replace("| Because", "| Root only. Because"))

    def test_kept_patch_without_root_only(self):
        with self.assertRaises(SystemExit):
            render.render(MODULE, README, {"foo"})

    def test_unknown_module(self):
        with self.assertRaises(SystemExit):
            render.render("", README)

    def test_unknown_patch(self):
        with self.assertRaises(SystemExit):
            render.render(MODULE.replace("a.patch", "b.patch"), README)

    def test_unlisted_patch(self):
        with self.assertRaises(SystemExit):
            render.render(
                MODULE.replace(
                    '["//patches/foo:a.patch"]',
                    '["//patches/foo:a.patch", "//patches/foo:b.patch"]',
                ),
                README,
            )

    def test_unlisted_module(self):
        module = MODULE + MODULE.replace("foo", "bar")
        with self.assertRaises(SystemExit):
            render.render(module, README)

    def test_patches_across_rows(self):
        readme = README + "| `foo` | 1.0 | `b.patch` | Other |\n"
        module = MODULE.replace(
            '["//patches/foo:a.patch"]',
            '["//patches/foo:a.patch", "//patches/foo:b.patch"]',
        )
        self.assertIn(
            "| `foo` | 2.0 | `b.patch` | Other |",
            render.render(module, readme),
        )

    def test_repo_rule_patch_unlisted(self):
        module = (
            MODULE
            + 'dx_pins.archive(\n    name = "bar",\n    patches = ["//patches/bar:x.patch"],\n)\n'
        )
        with self.assertRaises(SystemExit):
            render.render(module, README)

    def test_repo_rule_patch_listed(self):
        module = (
            MODULE
            + 'dx_pins.archive(\n    name = "bar",\n    patches = ["//patches/bar:x.patch"],\n)\n'
        )
        readme = README + "\n## bar\n\nPatches `x.patch`.\n"
        self.assertIn("## bar", render.render(module, readme))

    def test_repo_rule_patch_in_other_section(self):
        module = (
            MODULE
            + 'dx_pins.archive(\n    name = "bar",\n    patches = ["//patches/bar:x.patch"],\n)\n'
        )
        readme = README + "\n## baz\n\nPatches `x.patch`.\n"
        with self.assertRaises(SystemExit):
            render.render(module, readme)

    def test_override_patch_in_other_directory(self):
        module = MODULE.replace('"//patches/foo:a.patch"', '"//patches/qux:a.patch"')
        self.assertIn("| `foo` | 2.0 | `a.patch` |", render.render(module, README))

    def test_unpatched_dep_row(self):
        module = MODULE + 'bazel_dep(name = "bar", version = "3.1")\n'
        readme = README + "| `bar` | 1.0 | none | Root only. Newer |\n"
        self.assertIn(
            "| `bar` | 3.1 | none | Root only. Newer |", render.render(module, readme)
        )

    def test_unpatched_row_without_dep(self):
        with self.assertRaises(SystemExit):
            render.render(
                MODULE, README + "| `bar` | 1.0 | none | Root only. Newer |\n"
            )


if __name__ == "__main__":
    unittest.main()
