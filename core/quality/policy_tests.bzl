"""Unit and analysis tests for workspace policy."""

load("//core/quality/private:generated_policy.bzl", "generated_families_error")
load("//core/quality/private:native_config_impl.bzl", "CONFIG_REQUIRED_TOOLS", "base_dirs")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":policy.bzl", "merge_configs", "merge_policy")

visibility(["//core/quality/tests"])

def policy_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "generated_families_error accepts capability and disabled keys",
                generated_families_error("p", {"python": {"disabled": ["audit"], "lint": ["ruff"]}}),
                "",
            ),
            expect_equal(
                "generated_families_error rejects an unknown spec key",
                generated_families_error("p", {"python": {"lints": ["ruff"]}}),
                "dx_generated_policy (p): family 'python' has unknown key 'lints'; use one of lint, typecheck, format, audit, disabled",
            ),
            expect_equal(
                "merge_policy keeps the base without sections",
                merge_policy({"rust": "r", "python": "p"}, [], [], True),
                ({"rust": "r", "python": "p"}, ""),
            ),
            expect_equal(
                "merge_policy lets a section replace a base family",
                merge_policy({"rust": "r", "python": "p"}, [("python", "p2")], [], True),
                ({"rust": "r", "python": "p2"}, ""),
            ),
            expect_equal(
                "merge_policy adds a new family",
                merge_policy({"rust": "r"}, [("go", "g")], [], True),
                ({"rust": "r", "go": "g"}, ""),
            ),
            expect_equal(
                "merge_policy drops a disabled family",
                merge_policy({"rust": "r", "python": "p"}, [], ["rust"], True),
                ({"python": "p"}, ""),
            ),
            expect_equal(
                "merge_policy rejects disabled without extends",
                merge_policy({}, [], ["rust"], False)[1],
                "workspace_policy: 'disabled' needs 'extends'",
            ),
            expect_equal(
                "merge_policy rejects disabling a family the base lacks",
                merge_policy({"rust": "r"}, [], ["go"], True)[1],
                "workspace_policy: cannot disable family 'go', which the base policy does not have",
            ),
            expect_equal(
                "merge_policy rejects a family both disabled and provided",
                merge_policy({"rust": "r"}, [("rust", "r2")], ["rust"], True)[1],
                "workspace_policy: family 'rust' is both disabled and provided",
            ),
            expect_equal(
                "merge_policy rejects a family provided twice",
                merge_policy({}, [("go", "a"), ("go", "b")], [], False)[1],
                "workspace_policy: family 'go' is provided twice",
            ),
            expect_equal(
                "merge_configs keeps the base without entries",
                merge_configs({"ruff": "a"}, []),
                ({"ruff": "a"}, ""),
            ),
            expect_equal(
                "merge_configs lets an entry override the base",
                merge_configs({"ruff": "a"}, [("ruff", "b")]),
                ({"ruff": "b"}, ""),
            ),
            expect_equal(
                "merge_configs adds a tool",
                merge_configs({"ruff": "a"}, [("vale", "v")]),
                ({"ruff": "a", "vale": "v"}, ""),
            ),
            expect_equal(
                "merge_configs rejects a tool listed twice",
                merge_configs({}, [("ruff", "a"), ("ruff", "b")])[1],
                "workspace_policy: configs lists tool 'ruff' twice",
            ),
        ],
    )

EXPECTED_POLICY_OBSERVATIONS = """subject //core/quality/tests:disable_policy_under_test
field disabled.python.audit=False
field disabled.python.format=False
field disabled.python.lint=False
field disabled.python.typecheck=False
field family.python.audit=
field family.python.format=
field family.python.lint=lint-a
field family.python.typecheck=
aspect_field aspect_seen=True
aspect_field has_subject=True
aspect_field subject_label=//core/quality/tests:disable_policy_under_test
aspect_field transitive_count=0
subject //core/quality/tests:extends_policy_under_test
field disabled.python.audit=False
field disabled.python.format=False
field disabled.python.lint=False
field disabled.python.typecheck=False
field disabled.rust.audit=False
field disabled.rust.format=False
field disabled.rust.lint=False
field disabled.rust.typecheck=False
field family.python.audit=
field family.python.format=
field family.python.lint=lint-a
field family.python.typecheck=
field family.rust.audit=
field family.rust.format=fmt-a
field family.rust.lint=lint-a,lint-b
field family.rust.typecheck=
aspect_field aspect_seen=True
aspect_field has_subject=True
aspect_field subject_label=//core/quality/tests:extends_policy_under_test
aspect_field transitive_count=0
subject //core/quality/tests:override_policy_under_test
field disabled.python.audit=False
field disabled.python.format=False
field disabled.python.lint=False
field disabled.python.typecheck=False
field disabled.rust.audit=False
field disabled.rust.format=False
field disabled.rust.lint=False
field disabled.rust.typecheck=False
field family.python.audit=
field family.python.format=
field family.python.lint=lint-b
field family.python.typecheck=
field family.rust.audit=
field family.rust.format=fmt-a
field family.rust.lint=lint-a,lint-b
field family.rust.typecheck=
aspect_field aspect_seen=True
aspect_field has_subject=True
aspect_field subject_label=//core/quality/tests:override_policy_under_test
aspect_field transitive_count=0
subject //core/quality/tests:policy_under_test
field disabled.python.audit=False
field disabled.python.format=False
field disabled.python.lint=False
field disabled.python.typecheck=False
field disabled.rust.audit=False
field disabled.rust.format=False
field disabled.rust.lint=False
field disabled.rust.typecheck=False
field family.python.audit=
field family.python.format=
field family.python.lint=lint-a
field family.python.typecheck=
field family.rust.audit=
field family.rust.format=fmt-a
field family.rust.lint=lint-a,lint-b
field family.rust.typecheck=
aspect_field aspect_seen=True
aspect_field has_subject=True
aspect_field subject_label=//core/quality/tests:policy_under_test
aspect_field transitive_count=0"""

def policy_analysis_tests(name):
    starlark_test(
        name = name,
        mode = "analysis",
        subjects = [
            ":policy_under_test",
            ":extends_policy_under_test",
            ":override_policy_under_test",
            ":disable_policy_under_test",
        ],
        expected_observations = EXPECTED_POLICY_OBSERVATIONS,
        ignored_observations = ["aspect_field field_count="],
    )

_PROFILE_CONFIG_FIELDS = {
    "config." + tool_id: "shipped:" + directory
    for tool_id, directory in base_dirs().items()
    if tool_id not in CONFIG_REQUIRED_TOOLS
} | {"config.vale": "core/quality/corpus_vale.ini"}

EXPECTED_PROFILE_OBSERVATIONS = "\n".join(
    ["subject //core/quality/tests:generated_policy_under_test"] +
    ["field %s=%s" % (key, _PROFILE_CONFIG_FIELDS[key]) for key in sorted(_PROFILE_CONFIG_FIELDS.keys())],
) + """
field disabled.python.audit=False
field disabled.python.format=False
field disabled.python.lint=False
field disabled.python.typecheck=False
field family.python.audit=
field family.python.format=
field family.python.lint=lint-a
field family.python.typecheck=
aspect_field aspect_seen=True
aspect_field has_subject=True
aspect_field subject_label=//core/quality/tests:generated_policy_under_test
aspect_field transitive_count=0
subject //core/quality/tests:merged_generated_policy_under_test
field disabled.python.audit=False
field disabled.python.format=False
field disabled.python.lint=False
field disabled.python.typecheck=False
field disabled.rust.audit=True
field disabled.rust.format=False
field disabled.rust.lint=False
field disabled.rust.typecheck=False
field family.python.audit=
field family.python.format=
field family.python.lint=ruff
field family.python.typecheck=
field family.rust.audit=
field family.rust.format=rustfmt
field family.rust.lint=clippy,typos
field family.rust.typecheck=rustc
aspect_field aspect_seen=True
aspect_field has_subject=True
aspect_field subject_label=//core/quality/tests:merged_generated_policy_under_test
aspect_field transitive_count=0"""

def policy_profile_analysis_tests(name):
    starlark_test(
        name = name,
        mode = "analysis",
        subjects = [
            ":generated_policy_under_test",
            ":merged_generated_policy_under_test",
        ],
        expected_observations = EXPECTED_PROFILE_OBSERVATIONS,
        ignored_observations = ["aspect_field field_count="],
    )
