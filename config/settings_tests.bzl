"""Analysis tests pinning the frozen quality settings defaults."""

load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")
load("//core/quality:curated_defaults.bzl", "CURATED_DEFAULTS")
load("//core/quality:policy.bzl", "CAPABILITIES")
load("//core/quality/private:native_config_impl.bzl", "CONFIG_REQUIRED_TOOLS", "base_dirs", "config_tool_ids")
load(":config_flags.bzl", "CONFIG_FLAG_DEFAULTS")
load(":runtime_reset.bzl", "RUNTIME_RESET_CARRIED", "RUNTIME_RESET_SETTINGS", "runtime_reset_scala")
load(":tool_defaults.bzl", "TOOL_DEFAULTS")

visibility("private")

_CANONICAL_PREFIX = "@@"  # buildifier: disable=canonical-repository

EXPECTED_OBSERVATIONS = """subject //config:settings_under_test
field python_version=3.12
field workspace={prefix}//.dx:policy
aspect_field aspect_seen=True
aspect_field has_subject=True
aspect_field subject_label=//config:settings_under_test
aspect_field transitive_count=0""".format(prefix = _CANONICAL_PREFIX)

def settings_tests(name):
    starlark_test(
        name = name,
        mode = "analysis",
        subjects = [":settings_under_test"],
        expected_observations = EXPECTED_OBSERVATIONS,
        ignored_observations = ["aspect_field field_count="],
    )

EXEC_EXPECTED_OBSERVATIONS = """subject //config:exec_settings_under_test
field exec_python_version=3.12
field exec_workspace={prefix}//config:default_workspace_policy
aspect_field aspect_seen=True
aspect_field has_subject=True
aspect_field subject_label=//config:exec_settings_under_test
aspect_field transitive_count=0""".format(prefix = _CANONICAL_PREFIX)

def exec_settings_tests(name):
    starlark_test(
        name = name,
        mode = "analysis",
        subjects = [":exec_settings_under_test"],
        expected_observations = EXEC_EXPECTED_OBSERVATIONS,
        ignored_observations = ["aspect_field field_count="],
    )

def tool_flag_scope_tests(name):
    """Declares a test that every tool label_flag declared before it in the package keeps its value in the exec."""
    unscoped = sorted([
        rule_name
        for rule_name, rule in native.existing_rules().items()
        if rule["kind"] == "label_flag" and rule_name.startswith("tool_") and rule.get("scope") != "universal"
    ])
    defaults = {
        rule_name: rule.get("build_setting_default")
        for rule_name, rule in native.existing_rules().items()
        if rule["kind"] == "label_flag" and rule_name.startswith("tool_")
    }
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal("tool_flags_without_universal_scope", unscoped, []),
            expect_equal("tool_flags_match_tool_defaults", {k: str(Label(v)) for k, v in defaults.items()}, {k: str(Label(v)) for k, v in TOOL_DEFAULTS.items()}),
        ],
    )

# Configs the repo's own dx.toml points at checked-in files instead of the shipped base.
_WORKSPACE_CONFIG_OVERRIDES = {
    "biome": "biome.json",
    "buildifier": ".buildifier.json",
    "clang_format": ".clang-format",
    "lychee": "lychee.toml",
    "ruff": "ruff.toml",
    "rustfmt": "rustfmt.toml",
    "scalafmt": ".scalafmt.conf",
    "shellcheck": ".shellcheckrc",
    "typos": "typos.toml",
}

# The repo's own dx.toml keeps taplo for TOML instead of the curated tombi.
_WORKSPACE_FAMILY_OVERRIDES = {
    "family.toml.format": "taplo",
    "family.toml.lint": "taplo,typos",
}

def _expected_workspace_fields():
    fields = {}
    for tool_id in base_dirs():
        if tool_id not in CONFIG_REQUIRED_TOOLS:
            fields["config." + tool_id] = "shipped:" + base_dirs()[tool_id]
    fields.update({"config." + tool_id: path for tool_id, path in _WORKSPACE_CONFIG_OVERRIDES.items()})
    for family_id, entry in CURATED_DEFAULTS.items():
        for capability in CAPABILITIES:
            fields["family.%s.%s" % (family_id, capability)] = ",".join(entry[capability])
            fields["disabled.%s.%s" % (family_id, capability)] = str(not entry[capability])
    fields.update(_WORKSPACE_FAMILY_OVERRIDES)
    return fields

def _expected_workspace_observations():
    fields = _expected_workspace_fields()
    lines = ["subject //config:workspace_policy_under_test"]
    lines += ["field %s=%s" % (key, fields[key]) for key in sorted(fields.keys())]
    lines += [
        "aspect_field aspect_seen=True",
        "aspect_field has_subject=True",
        "aspect_field subject_label=//config:workspace_policy_under_test",
        "aspect_field transitive_count=0",
    ]
    return "\n".join(lines)

def workspace_policy_tests(name):
    starlark_test(
        name = name,
        mode = "analysis",
        subjects = [":workspace_policy_under_test"],
        expected_observations = _expected_workspace_observations(),
        ignored_observations = ["aspect_field field_count="],
    )

def runtime_reset_tests(name):
    """Declares a test that every setting the llvm runtime transitions reset has a carried value other than its default."""
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "runtime_reset_carried_settings",
                sorted([str(setting) for setting in RUNTIME_RESET_CARRIED]),
                sorted([str(setting) for setting in RUNTIME_RESET_SETTINGS]),
            ),
            expect_equal(
                "runtime_reset_carried_defaults",
                sorted([str(setting) for setting, value in RUNTIME_RESET_CARRIED.items() if RUNTIME_RESET_SETTINGS.get(setting) == value]),
                [],
            ),
            expect_equal("runtime_reset_scala_single_version", runtime_reset_scala("3.3.9", ["3.3.9"], True).values(), []),
            expect_equal("runtime_reset_scala_default", runtime_reset_scala("3.3.9", ["3.3.9", "2.13.16"], False).values(), ["3.3.9"]),
            expect_equal("runtime_reset_scala_carried", runtime_reset_scala("3.3.9", ["3.3.9", "2.13.16"], True).values(), ["2.13.16"]),
        ],
    )

def config_flag_tests(name):
    """Declares a test that each tool reading a native config has a //config:config_<tool> flag defaulting to its shipped config."""
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "config_flag_defaults",
                CONFIG_FLAG_DEFAULTS,
                {
                    "config_" + tool: "//core/quality/configs/%s:config" % base_dirs()[tool] if tool in base_dirs() else "//config:no_config"
                    for tool in config_tool_ids()
                },
            ),
        ],
    )
