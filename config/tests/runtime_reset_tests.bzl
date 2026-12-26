"""Tests for the settings the llvm runtime transitions reset."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("@dx_langs//:langs.bzl", "LANGS")
load("//config:lang_settings.bzl", "lang_settings_bzl", "needs_cc", "scala_versions_bzl")
load("//config:runtime_reset.bzl", "LANG_CARRIED", "LANG_RESET", "RUNTIME_RESET_CARRIED", "RUNTIME_RESET_SETTINGS", "runtime_reset_langs", "runtime_reset_scala", "transition_settings", "unknown_langs")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test", "target_test")

visibility("private")

_SETTINGS_LANGS = sorted([
    name
    for name, lang in LANGS.items()
    if lang.get("setup", {}).get("build_settings", False)
])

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
            expect_equal("runtime_reset_langs", sorted(LANG_RESET.keys()), _SETTINGS_LANGS),
            expect_equal("runtime_reset_langs_carried", sorted(LANG_CARRIED.keys()), _SETTINGS_LANGS),
            expect_equal(
                "runtime_reset_langs_on",
                [str(setting) for table in LANG_RESET.values() for setting in table if setting not in RUNTIME_RESET_SETTINGS],
                [],
            ),
            expect_equal("runtime_reset_langs_off", runtime_reset_langs({"go": {"a": 1}, "rust": {"b": 2}}, ["go"]), {"b": 2}),
            expect_equal(
                "runtime_reset_transition_settings",
                transition_settings({"extra_toolchains": [], Label("//zig:kcov"): True}),
                {"//command_line_option:extra_toolchains": [], str(Label("//zig:kcov")): True},
            ),
            expect_equal("lang_settings_unset", lang_settings_bzl(None).endswith("\nSETTINGS_OFF = []\n"), True),
            expect_equal("lang_settings_empty", lang_settings_bzl("").endswith("\nSETTINGS_OFF = []\n"), True),
            expect_equal("lang_settings_off", lang_settings_bzl("go,rust").endswith("\nSETTINGS_OFF = [\"go\",\"rust\"]\n"), True),
            expect_equal("lang_settings_scala_on", "rules_scala_config//:config.bzl" in scala_versions_bzl("go"), True),
            expect_equal("lang_settings_scala_off", "load(" in scala_versions_bzl("go,scala"), False),
            expect_equal("lang_settings_never_load", "load(" in lang_settings_bzl("go"), False),
            expect_equal(
                "needs_cc",
                [needs_cc(families, {"c": {"setup": {"cc_toolchains": True}}, "go": {"setup": {}}, "java": {}}) for families in [None, "", "core,json", "go,java", "core,go", "c,go"]],
                [True, True, True, False, False, True],
            ),
            expect_equal("runtime_reset_langs_unknown", unknown_langs({"go": {}, "rust": {}}, ["go", "off"]), ["off"]),
        ],
    )

def _package(setting):
    return ("@" + setting.repo_name if setting.repo_name else "") + "//" + setting.package

def shared_reset_packages(name, **kwargs):
    """Writes the package of each setting that the llvm runtime transitions reset whatever DX_LANG_SETTINGS_OFF lists, one per line."""
    write_file(
        name = name,
        out = name + ".txt",
        content = sorted({
            _package(setting): None
            for setting in RUNTIME_RESET_SETTINGS
            if type(setting) == "Label" and not any([setting in table for table in LANG_RESET.values()])
        }) + [""],
        **kwargs,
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
