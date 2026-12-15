"""Tests for users."""

import os
import re
from pathlib import Path

import pytest
import users

MIN_PATCH_DIRECTORIES = 40
MIN_USER_PATCHES = 20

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


class TestUsers:
    """Tests for users."""

    def test_patched_modules(self) -> None:
        """Check patched modules."""
        assert users.patched_modules(MODULE) == [
            ("foo", "2.0", 1, [("foo", "a.patch"), ("foo", "b.patch")], False, True),
            ("bar", "3.0", 0, [("bar", "c.patch")], False, False),
        ]

    def test_one_line_override_stays_apart(self) -> None:
        """Check one line override stays apart."""
        module = (
            'single_version_override(module_name = "one", version = "1", '
            'patches = ["//patches/one:a.patch"])\n' + MODULE
        )
        names = [found[0] for found in users.patched_modules(module)]
        assert names == ["one", "foo", "bar"]

    def test_rules_dx_label(self) -> None:
        """Check rules dx label."""
        module = MODULE.replace('"//patches/bar', '"@rules_dx//patches/bar')
        assert users.patched_modules(module)[1][3] == [("bar", "c.patch")]

    def test_reads_calls_not_text(self) -> None:
        """Check comments and parentheses in strings do not change what is read."""
        module = (
            "# single_version_override(\n"
            '#     patches = ["//patches/old:x.patch"],\n'
            "# )\n"
            "bazel_dep(\n"
            '    name = "bar",\n'
            '    version = "3.0)",  # not dev_dependency = True\n'
            ")\n"
            + MODULE.replace('bazel_dep(name = "bar", version = "3.0")\n', "")
        )
        assert users.patched_modules(module)[1] == (
            "bar",
            "3.0)",
            0,
            [("bar", "c.patch")],
            False,
            False,
        )
        assert ("old", "x.patch") not in users.patch_labels(module)

    def test_patch_outside_patches_package(self) -> None:
        """Check a patch dx generate cannot copy fails with its line."""
        module = MODULE.replace('"//patches/bar:c.patch"', '"//third_party:c.patch"')
        with pytest.raises(SystemExit, match=r"MODULE\.bazel:\d+: the bar override"):
            users.patched_modules(module)

    def test_patches_must_be_a_literal(self) -> None:
        """Check a computed patches list fails instead of being skipped."""
        module = MODULE.replace(
            'patches = ["//patches/bar:c.patch"]', "patches = BAR_PATCHES"
        )
        with pytest.raises(SystemExit, match="patches must be a literal"):
            users.patched_modules(module)

    def test_dev_dependency_marks_opt_in(self) -> None:
        """Check dev dependency marks opt in."""
        module = (
            'bazel_dep(name = "bar", version = "3.0", dev_dependency = True)\n'
            + MODULE.replace('bazel_dep(name = "bar", version = "3.0")\n', "")
        )
        assert users.plan(module, {"foo", "bar"})[1] == (
            "bar",
            "3.0",
            0,
            True,
            [("bar", "c.patch")],
        )

    def test_module_without_bazel_dep_marks_opt_in(self) -> None:
        """Check a module reached only through another module's deps is opt in."""
        module = (
            'bazel_dep(name = "grpc", version = "1.0", dev_dependency = True)\n'
            "single_version_override(\n"
            '    module_name = "rules_perl",\n'
            '    patches = ["//patches/rules_perl_bcr:a.patch"],\n'
            '    version = "2.1.0",\n'
            ")\n"
        )
        assert users.plan(module, {"rules_perl"}) == [
            ("rules_perl", "2.1.0", 0, True, [("rules_perl_bcr", "a.patch")]),
        ]

    def test_plan_lists_every_patched_module(self) -> None:
        """Check plan lists every patched module."""
        assert [found[0] for found in users.plan(MODULE, {"foo", "bar"})] == [
            "foo",
            "bar",
        ]

    def test_plan_leaves_out_root_only_patches(self) -> None:
        """Check plan leaves out root only patches."""
        assert users.plan(MODULE, {"foo", "bar"}, {("foo", "b.patch")})[0] == (
            "foo",
            "2.0",
            1,
            True,
            [("foo", "a.patch")],
        )

    def test_archive_override_patches_are_planned(self) -> None:
        """Check archive override patches are planned."""
        module = (
            'bazel_dep(name = "pin", version = "4.0")\n'
            "archive_override(\n"
            '    module_name = "pin",\n'
            "    patch_strip = 1,\n"
            '    patches = ["//patches/pin:root.patch"],\n'
            '    urls = ["https://example.com/pin.tar.gz"],\n'
            ")\n"
        )
        assert users.plan(
            module,
            {"pin"},
            {("pin", "root.patch")},
            [("pin", "pin", "consumer.patch")],
        ) == [("pin", "4.0", 1, False, [("pin", "consumer.patch")])]

    def test_consumer_only_patch_of_unpatched_module(self) -> None:
        """Check consumer only patch of unpatched module."""
        with pytest.raises(SystemExit):
            users.plan(
                MODULE, {"foo", "bar"}, consumer_only=[("qux", "qux", "a.patch")]
            )

    def test_stale_root_only_patch(self) -> None:
        """Check stale root only patch."""
        with pytest.raises(SystemExit):
            users.plan(MODULE, {"foo", "bar"}, {("foo", "gone.patch")})

    def test_unlisted_module(self) -> None:
        """Check unlisted module."""
        with pytest.raises(SystemExit):
            users.plan(MODULE, {"foo"})

    def test_user_module_without_patches(self) -> None:
        """Check user module without patches."""
        with pytest.raises(SystemExit):
            users.plan(MODULE, {"foo", "bar", "baz"})

    def test_patch_cmds(self) -> None:
        """Check patch cmds."""
        module = MODULE.replace(
            '    version = "2.0",', '    patch_cmds = ["x"],\n    version = "2.0",'
        )
        with pytest.raises(SystemExit):
            users.plan(module, {"foo", "bar"})

    def test_every_patch_directory_is_applied(self) -> None:
        """Check every patch directory is applied."""
        build = Path(os.environ["ROOT_BUILD"]).read_text(encoding="utf-8")
        module = Path(os.environ["ROOT_MODULE"]).read_text(encoding="utf-8")
        directories = set(re.findall(r'"//patches/([^:"]+):module_srcs"', build))
        assert len(directories) > MIN_PATCH_DIRECTORIES
        used = {package for package, _ in users.patch_labels(module)}
        assert sorted(directories - used) == [], (
            "patches/ directories no MODULE.bazel label applies"
        )
        assert sorted(used - directories) == [], (
            "labels into patches/ directories the root BUILD.bazel does not list"
        )

    def test_consumer_patches_do_not_depend_on_rules_dx(self) -> None:
        """Check consumer patches do not depend on rules dx."""
        paths = os.environ["USER_PATCHES"].split()
        assert len(paths) > MIN_USER_PATCHES
        found: list[str] = []
        for path in paths:
            found += [
                f"{path}: {text}"
                for text in users.rules_dx_dependencies(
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
            return users.rules_dx_dependencies(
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
            users.rules_dx_dependencies(
                '--- a/x\n+++ b/x\n-bazel_dep(name = "rules_dx")\n "@rules_dx//x"\n'
            )
            == []
        )

    def test_rust(self) -> None:
        """Check rust."""
        text = users.rust(
            [("foo", "2.0", 1, False, [("foo", "a.patch")])],
            "copies",
            "1.0",
            ["linux_amd64,go.tgz,abc"],
        )
        assert (
            'Module { name: "foo", opt_in: false, patch_strip: 1, '
            'patches: &[Patch { file: "a.patch", '
            'text: include_str!("copies/foo/a.patch") }], version: "2.0" }' in text
        )
        assert '("linux_amd64", "go.tgz", "abc")' in text
        assert "copies//" not in text

    def test_rust_declares_struct_fields_alphabetically(self) -> None:
        """Check the generated structs keep their fields alphabetical."""
        text = users.rust([], "copies", "1.0", [])
        for struct in ("Patch", "Module"):
            body = text.split(f"pub struct {struct} {{")[1].split("}")[0]
            names = re.findall(r"pub (\w+):", body)
            assert names == sorted(names)

    def test_rust_places_consts_before_types(self) -> None:
        """Check rust places consts before types."""
        text = users.rust([], "copies", "1.0", [])
        consts = [
            text.index(name) for name in ("pub const MODULES", "pub const GO_SDKS")
        ]
        types = [text.index(name) for name in ("pub struct Patch", "pub struct Module")]
        assert max(consts) < min(types)
