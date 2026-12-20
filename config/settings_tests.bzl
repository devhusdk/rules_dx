"""Analysis tests pinning the frozen quality settings defaults."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test", "target_test")
load("//core/quality:curated_defaults.bzl", "CURATED_DEFAULTS")
load("//core/quality:policy.bzl", "CAPABILITIES")
load("//core/quality/private:native_config_impl.bzl", "CONFIG_REQUIRED_TOOLS", "base_dirs", "config_tool_ids")
load(":config_flags.bzl", "CONFIG_FLAG_DEFAULTS")
load(":runtime_reset.bzl", "RUNTIME_RESET_CARRIED", "RUNTIME_RESET_SETTINGS", "runtime_reset_scala", "transition_settings")
load(":rust_settings.bzl", "rust_settings_bzl")

visibility("private")

_CANONICAL_PREFIX = "@@"

EXPECTED_OBSERVATIONS = """subject //config:settings_under_test
field prebuilt=True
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
field exec_prebuilt=False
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
            expect_equal(
                "runtime_reset_transition_settings",
                transition_settings({"experimental_use_llvm_covmap": True, Label("//zig:kcov"): True}),
                {"//command_line_option:experimental_use_llvm_covmap": True, str(Label("//zig:kcov")): True},
            ),
            expect_equal("rust_settings_unset", rust_settings_bzl(None).endswith("\nRUST_SETTINGS = True\n"), True),
            expect_equal("rust_settings_empty", rust_settings_bzl("").endswith("\nRUST_SETTINGS = True\n"), True),
            expect_equal("rust_settings_off", rust_settings_bzl("off").endswith("\nRUST_SETTINGS = False\n"), True),
            expect_equal("rust_settings_unknown", rust_settings_bzl("on"), None),
        ],
    )

def _root_probe_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.write(out, "")
    return [DefaultInfo(files = depset([out]))]

root_probe = rule(
    implementation = _root_probe_impl,
    doc = "Writes one file, so dependents can read the output root of its configuration.",
)

_runtime_reset_transition = transition(
    implementation = lambda _settings, _attr: transition_settings(RUNTIME_RESET_SETTINGS),
    inputs = [],
    outputs = transition_settings(RUNTIME_RESET_SETTINGS).keys(),
)

def _runtime_reset_forward_impl(ctx):
    return [ctx.attr.probe[0][DefaultInfo]]

runtime_reset_forward = rule(
    implementation = _runtime_reset_forward_impl,
    doc = "Forwards a probe built with the llvm runtime reset settings applied.",
    attrs = {"probe": attr.label(doc = "Probe to build with the reset applied.", cfg = _runtime_reset_transition, mandatory = True)},
)

ExecRootsInfo = provider(
    doc = "Output roots of a probe built in the exec configuration, with and without the runtime reset.",
    fields = {"exec": "Root without the reset.", "reset": "Root with the reset."},
)

def _root(target):
    return target[DefaultInfo].files.to_list()[0].root.path

def _exec_roots_impl(ctx):
    return [ExecRootsInfo(exec = _root(ctx.attr.exec), reset = _root(ctx.attr.reset))]

exec_roots = rule(
    implementation = _exec_roots_impl,
    doc = "Reports the exec output roots of a probe and of the same probe behind the runtime reset.",
    attrs = {
        "exec": attr.label(doc = "Probe built in the exec configuration.", cfg = "exec", mandatory = True),
        "reset": attr.label(doc = "runtime_reset_forward built in the exec configuration.", cfg = "exec", mandatory = True),
    },
)

def _runtime_reset_root_test_impl(env, target):
    roots = target[ExecRootsInfo]
    asserts.equals(env, roots.exec, roots.reset, "the llvm runtime reset moves the exec output root")

runtime_reset_root_test = target_test(_runtime_reset_root_test_impl)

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
