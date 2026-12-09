"""Analysis tests pinning the frozen quality settings defaults."""

load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")
load("//core/quality:curated_defaults.bzl", "CURATED_DEFAULTS")
load("//core/quality:policy.bzl", "CAPABILITIES")
load("//core/quality/private:native_config_impl.bzl", "CONFIG_REQUIRED_TOOLS", "base_dirs", "config_tool_ids")
load(":config_flags.bzl", "CONFIG_FLAG_DEFAULTS")
load(":runtime_reset.bzl", "RUNTIME_RESET_CARRIED", "RUNTIME_RESET_SETTINGS", "runtime_reset_scala")
load(":rust_settings.bzl", "rust_settings_bzl")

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
    """Declares a test that every tool label_flag declared before it in the package comes from quality_tool_flag with target scope."""
    stray = sorted([
        rule_name
        for rule_name, rule in native.existing_rules().items()
        if rule["kind"] == "label_flag" and rule_name.startswith("tool_") and (rule.get("generator_function") != "quality_tool_flag" or rule.get("scope") != "target")
    ])
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal("tool_flags_outside_quality_tool_flag", stray, []),
        ],
    )

_PINNED_SHIPPED_CONFIGS = {
    "config.buf": "shipped:buf",
    "config.hadolint": "shipped:hadolint",
    "config.yamllint": "shipped:yamllint",
}

_WORKSPACE_FAMILY_OVERRIDES = {
    "family.toml.format": "taplo",
    "family.toml.lint": "taplo,typos",
}

def _expected_workspace_fields():
    fields = {}
    for tool_id in base_dirs():
        if tool_id not in CONFIG_REQUIRED_TOOLS:
            fields["config." + tool_id] = "shipped:" + base_dirs()[tool_id]
    fields.update(_PINNED_SHIPPED_CONFIGS)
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
            expect_equal("runtime_reset_rust_settings", Label("@rules_rust//rust/settings:clippy_flag") in RUNTIME_RESET_SETTINGS, True),
            expect_equal("rust_settings_unset", rust_settings_bzl(None).endswith("\nRUST_SETTINGS = True\n"), True),
            expect_equal("rust_settings_empty", rust_settings_bzl("").endswith("\nRUST_SETTINGS = True\n"), True),
            expect_equal("rust_settings_off", rust_settings_bzl("off").endswith("\nRUST_SETTINGS = False\n"), True),
            expect_equal("rust_settings_unknown", rust_settings_bzl("on"), None),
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
