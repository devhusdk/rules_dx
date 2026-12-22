"""Unit and analysis tests for workspace policy."""

load("//core/quality/private:families_policy.bzl", "families_error")
load("//core/quality/private:native_config_impl.bzl", "CONFIG_REQUIRED_TOOLS", "base_dirs")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":policy.bzl", "CAPABILITIES", "FamilyPolicyInfo", "merge_configs", "merge_policy", "override_families")

visibility(["//core/quality/tests"])

def _family(family_id, disabled, **selections):
    return FamilyPolicyInfo(
        disabled = disabled,
        family_id = family_id,
        **{capability: selections.get(capability, []) for capability in CAPABILITIES}
    )

_PYTHON = _family("python", ["audit"], format = ["ruff"], lint = ["ruff", "typos"], typecheck = ["ty"])

def policy_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "families_error accepts capability and disabled keys",
                families_error("p", {"python": {"disabled": ["audit"], "lint": ["ruff"]}}),
                "",
            ),
            expect_equal(
                "families_error rejects an unknown spec key",
                families_error("p", {"python": {"lints": ["ruff"]}}),
                "families_policy (p): family 'python' has unknown key 'lints'; use one of lint, typecheck, format, audit, disabled",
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
                "override_families keeps the base without entries",
                override_families({"python": _PYTHON}, []),
                ({"python": _PYTHON}, ""),
            ),
            expect_equal(
                "override_families replaces one capability and keeps the others",
                override_families({"python": _PYTHON}, ["python.lint=pydoclint,typos"]),
                ({"python": _family("python", ["audit"], format = ["ruff"], lint = ["pydoclint", "typos"], typecheck = ["ty"])}, ""),
            ),
            expect_equal(
                "override_families turns a capability off when it lists no tool",
                override_families({"python": _PYTHON}, ["python.typecheck="]),
                ({"python": _family("python", ["typecheck", "audit"], format = ["ruff"], lint = ["ruff", "typos"])}, ""),
            ),
            expect_equal(
                "override_families turns on a family the base lacks",
                override_families({}, ["rst.lint=vale"]),
                ({"rst": _family("rst", ["typecheck", "format", "audit"], lint = ["vale"])}, ""),
            ),
            expect_equal(
                "override_families drops a family and accepts one the base lacks",
                override_families({"python": _PYTHON}, ["python=off", "rst=off"]),
                ({}, ""),
            ),
            expect_equal(
                "override_families lets a later entry win",
                override_families({}, ["rst.lint=vale", "rst.lint=typos"]),
                ({"rst": _family("rst", ["typecheck", "format", "audit"], lint = ["typos"])}, ""),
            ),
        ] + [
            expect_equal(
                "override_families rejects " + entry,
                override_families({}, [entry])[1],
                "workspace_policy: override '%s' is neither '<family>.<capability>=<tools>' nor '<family>=off'; the capabilities are lint, typecheck, format, audit" % entry,
            )
            for entry in ["python", "python=on", "python.lint", "python.lints=ruff", ".lint=ruff", "=off"]
        ] + [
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
field family.rust.typecheck="""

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
    )

_PROFILE_CONFIG_FIELDS = {
    "config." + tool_id: "shipped:" + directory
    for tool_id, directory in base_dirs().items()
    if tool_id not in CONFIG_REQUIRED_TOOLS
} | {"config.vale": "core/quality/corpus_vale.ini"}

EXPECTED_PROFILE_OBSERVATIONS = "\n".join(
    ["subject //core/quality/tests:families_policy_under_test"] +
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
subject //core/quality/tests:overridden_policy_under_test
field disabled.python.audit=True
field disabled.python.format=True
field disabled.python.lint=False
field disabled.python.typecheck=False
field family.python.audit=
field family.python.format=
field family.python.lint=lint-a
field family.python.typecheck=type-a"""

def policy_profile_analysis_tests(name):
    starlark_test(
        name = name,
        mode = "analysis",
        subjects = [
            ":families_policy_under_test",
            ":overridden_policy_under_test",
        ],
        expected_observations = EXPECTED_PROFILE_OBSERVATIONS,
    )
