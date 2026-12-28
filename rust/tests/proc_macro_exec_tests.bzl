"""Analysis tests of proc macros built in the exec configuration without an exec copy of their users' deps."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_rust//rust:defs.bzl", "rust_analyzer_aspect", "rust_clippy_aspect", "rust_common", "rust_unpretty_aspect", "rustfmt_aspect")
load("@rules_rust//rust/private:providers.bzl", "ProcMacroExecInfo", "RustAnalyzerInfo")
load("@rules_rust//rust/private:utils.bzl", "encode_label_as_crate_name")
load("//core/quality:sources.bzl", "single_target")
load("//deploy/private:sbom.bzl", "DxSbomInfo", "dx_sbom_aspect")
load("//rust/private/quality:rust_clippy.bzl", "DxClippyInfo", "dx_clippy_aspect")
load("//tools/testing:analysis_actions.bzl", "actions_with_mnemonic")

visibility("private")

_FIXTURES = "//rust/tests/fixtures/proc_macro_exec:"

_FIXTURE_PATH = "rust/tests/fixtures/proc_macro_exec/"

_MACROS = ["proc_macro_exec_dx", "upstream_macro"]

_FORWARDED_ATTRS = ["actual", "target_actual", "upstream"]

_LINT_OVERRIDE = {
    "//rust/private/quality:shipped_clippy_flags": ["-Dmissing_docs"],
    "@rules_rust//rust/settings:clippy_flag": ["-Amissing_docs"],
}

_ClippyActionsInfo = provider(
    doc = "The dx Clippy actions behind a proc macro forwarder.",
    fields = {"actions": "list of Action: those of the target and of every target it forwards, in any configuration"},
)

def _clippy_actions_aspect_impl(target, ctx):
    actions = [action for action in target.actions if action.mnemonic == "Clippy"]
    for name in _FORWARDED_ATTRS:
        forwarded = single_target(getattr(ctx.rule.attr, name, None))
        if forwarded != None and _ClippyActionsInfo in forwarded:
            actions.extend(forwarded[_ClippyActionsInfo].actions)
    return [_ClippyActionsInfo(actions = actions)]

_clippy_actions_aspect = aspect(
    implementation = _clippy_actions_aspect_impl,
    doc = "Collects the Clippy actions dx_clippy_aspect declares behind a proc macro forwarder.",
    attr_aspects = _FORWARDED_ATTRS,
    required_aspect_providers = [DxClippyInfo],
)

_ExecDepsInfo = provider(doc = "Labels a crate lists in proc_macro_deps.", fields = {"labels": "The proc_macro_deps labels."})

def _exec_deps_aspect_impl(_target, ctx):
    return [_ExecDepsInfo(labels = [str(dep.label) for dep in getattr(ctx.rule.attr, "proc_macro_deps", [])])]

_exec_deps_aspect = aspect(implementation = _exec_deps_aspect_impl, doc = "Reports the proc_macro_deps of the target under test.")

def _check_crates(env, ctx, target):
    """Each fixture crate the action reads is built in exec exactly when it is a proc macro."""
    asserts.equals(env, [], target[_ExecDepsInfo].labels, "deps are copied into the exec-configured proc_macro_deps")
    crates = {}
    for action in actions_with_mnemonic(env, ctx.attr.mnemonic):
        for f in action.inputs.to_list():
            if f.extension in ("dll", "dylib", "rlib", "rmeta", "so") and f.short_path.startswith(_FIXTURE_PATH):
                crates.setdefault(f.basename.split("-")[0].removeprefix("lib"), {})[f.root.path] = True
    asserts.equals(env, sorted(ctx.attr.crates), sorted(crates.keys()))
    for crate, roots in crates.items():
        for root in roots:
            asserts.equals(env, crate in _MACROS, "-exec" in root, "{} is built in {}".format(crate, root))

def _check_sbom(env, _ctx, target):
    """The SBOM reaches the deps of a proc macro through its exec forwarder."""
    names = [file.basename for file in target[DxSbomInfo].metadata.to_list()]
    asserts.true(env, [name for name in names if name.startswith("macro_only_metadata")] != [], "SBOM misses macro_only, it has %s" % names)

def _check_rust_analyzer(env, _ctx, target):
    """rust-analyzer discovery describes a forwarded proc macro as its crate, with the crate's deps."""
    crate = target[rust_common.crate_info]
    info = target[RustAnalyzerInfo]
    asserts.equals(env, crate.name, info.crate.name)
    asserts.equals(env, sorted([dep.crate_info.name for dep in crate.deps.to_list() if dep.crate_info]), sorted([dep.crate.name for dep in info.deps]))

def _check_rust_analyzer_dylib(env, _ctx, target):
    """rust-analyzer discovery gets the exec-built dylib of a forwarded proc macro."""
    dylib = target[rust_common.crate_info].output
    asserts.true(env, dylib in target[RustAnalyzerInfo].proc_macro_dylibs.to_list(), "rust-analyzer misses " + dylib.path)

def _check_rust_analyzer_generated(env, _ctx, target):
    """rust-analyzer discovery builds every generated source of the crate it describes."""
    generated = [f.path for f in target[RustAnalyzerInfo].crate.srcs.to_list() if not f.is_source]
    asserts.true(env, len(generated) > 0, "{} has no generated sources".format(target.label))
    built = [f.path for f in target[OutputGroupInfo].rust_generated_srcs.to_list()]
    asserts.equals(env, [], [path for path in generated if path not in built], "discovery leaves these sources unbuilt")

def _check_clippy(env, _ctx, target):
    """The dx clippy aspect lints a forwarded proc macro."""
    asserts.true(env, len(target[DxClippyInfo].diagnostics) > 0, "no clippy diagnostics for " + str(target.label))

def _check_clippy_override(env, _ctx, target):
    """One Clippy lints a forwarded proc macro, with the workspace's flag after the shipped one it overrides, and reads the Clippy metadata of its crate deps."""
    info = target[DxClippyInfo]
    actions = target[_ClippyActionsInfo].actions
    asserts.equals(env, 1, len(actions), "want one Clippy action behind " + str(target.label))
    asserts.true(env, len(info.deps) > 0, "{} has no crate deps".format(target.label))
    for action in actions:
        outputs = action.outputs.to_list()
        asserts.equals(env, [], [f.path for f in info.diagnostics if f not in outputs], "Clippy does not write the diagnostics dx lint reads")
        given = [flag for flags in _LINT_OVERRIDE.values() for flag in flags]
        asserts.equals(env, given, [arg for arg in action.argv if arg.endswith("missing_docs")], "the missing_docs flags of the Clippy action")
        inputs = action.inputs.to_list()
        unread = [str(owner) for owner, dep in info.deps.items() if dep.variant == None or dep.variant.crate_info.metadata not in inputs]
        asserts.equals(env, [], unread, "Clippy does not read the Clippy metadata of these deps")

def _check_test_crate(env, ctx, target):
    """A test of a proc macro forwarder builds the proc macro and its crate deps, not its native link deps, for the target platform."""
    crate = target[rust_common.crate_info] if rust_common.crate_info in target else target[rust_common.test_crate_info].crate
    deps = {dep.crate_info.name: dep.crate_info.output for dep in crate.deps.to_list() if dep.crate_info}
    asserts.equals(env, sorted(ctx.attr.crates), sorted(deps.keys()))
    for name, output in deps.items():
        asserts.false(env, "-exec" in output.root.path, "{} is built in {}".format(name, output.root.path))

def _check_test_runfiles(env, _ctx, target):
    """A test of a proc macro forwarder runs with the data of the proc macro built for the target platform."""
    data = [f for f in target[DefaultInfo].default_runfiles.files.to_list() if f.basename == "upstream_macro_data.txt"]
    asserts.true(env, len(data) > 0, "the test misses the proc macro data")
    for f in data:
        asserts.false(env, "-exec" in f.root.path, "the proc macro data is built in " + f.root.path)

def _check_upstream_lint(env, _ctx, target):
    """The rules_rust clippy and rustfmt aspects check a proc macro through its forwarder."""
    groups = target[OutputGroupInfo]
    for group in ["clippy_checks", "rustfmt_checks"]:
        asserts.true(env, hasattr(groups, group) and len(getattr(groups, group).to_list()) > 0, "no {} for {}".format(group, target.label))

def _check_rustfmt(env, _ctx, target):
    """The rustfmt aspect checks the sources of a proc macro crate that also has generated sources."""
    groups = target[OutputGroupInfo]
    asserts.true(env, hasattr(groups, "rustfmt_checks") and len(groups.rustfmt_checks.to_list()) > 0, "no rustfmt_checks for " + str(target.label))

def _check_unpretty(env, _ctx, target):
    """The unpretty aspect expands the proc macro built in the target configuration, where rust_unpretty selects the nightly toolchain."""
    crate = target[ProcMacroExecInfo].target_crate
    outputs = target[OutputGroupInfo].rust_unpretty.to_list() if hasattr(target[OutputGroupInfo], "rust_unpretty") else []
    asserts.true(env, len(outputs) > 0, "no unpretty output for " + str(target.label))
    for f in outputs:
        asserts.equals(env, crate.label, f.owner, "unpretty expands " + str(f.owner))
        asserts.equals(env, crate[rust_common.crate_info].output.dirname, f.dirname)

def _check_instrumented(env, _ctx, target):
    """A proc macro forwarder carries InstrumentedFilesInfo, which wrappers and coverage expect of every crate."""
    asserts.true(env, InstrumentedFilesInfo in target, "{} has no InstrumentedFilesInfo".format(target.label))

def _check_fails(env, ctx, _target):
    """Analysis fails with the hint the user needs."""
    asserts.expect_failure(env, ctx.attr.message)

def _check_renamed(env, ctx, target):
    """A proc macro behind a forwarder is renamed by the forwarder's label when first-party crates are renamed."""
    asserts.equals(env, encode_label_as_crate_name(target.label.package, ctx.attr.forwarder), target[rust_common.crate_info].name)

_CHECKS = {
    "clippy": _check_clippy,
    "clippy_override": _check_clippy_override,
    "crates": _check_crates,
    "fails": _check_fails,
    "instrumented": _check_instrumented,
    "renamed": _check_renamed,
    "rust_analyzer": _check_rust_analyzer,
    "rust_analyzer_dylib": _check_rust_analyzer_dylib,
    "rust_analyzer_generated": _check_rust_analyzer_generated,
    "rustfmt": _check_rustfmt,
    "sbom": _check_sbom,
    "test_crate": _check_test_crate,
    "test_runfiles": _check_test_runfiles,
    "unpretty": _check_unpretty,
    "upstream_lint": _check_upstream_lint,
}

def _impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    for check in ctx.attr.checks:
        _CHECKS[check](env, ctx, target)
    return analysistest.end(env)

_ATTRS = {
    "checks": attr.string_list(doc = "The checks to run on the target under test.", mandatory = True),
    "crates": attr.string_list(doc = "The fixture crates the checked action reads."),
    "forwarder": attr.string(doc = "The name of the forwarder of the proc macro under test."),
    "message": attr.string(doc = "The text the expected analysis failure contains."),
    "mnemonic": attr.string(doc = "The mnemonic of the action whose crate inputs are checked."),
}

_observe_test = analysistest.make(
    _impl,
    attrs = _ATTRS,
    extra_target_under_test_aspects = [_exec_deps_aspect, dx_sbom_aspect, rust_analyzer_aspect, dx_clippy_aspect, rust_clippy_aspect, rustfmt_aspect],
)

_lint_override_test = analysistest.make(
    _impl,
    attrs = _ATTRS,
    config_settings = {str(Label(setting)): flags for setting, flags in _LINT_OVERRIDE.items()},
    extra_target_under_test_aspects = [dx_clippy_aspect, _clippy_actions_aspect],
)

_failure_test = analysistest.make(_impl, attrs = _ATTRS, expect_failure = True)

_renamed_test = analysistest.make(
    _impl,
    attrs = _ATTRS,
    config_settings = {str(Label("@rules_rust//rust/settings:rename_first_party_crates")): True},
)

_unpretty_test = analysistest.make(
    _impl,
    attrs = _ATTRS,
    config_settings = {str(Label("@rules_rust//rust/settings:unpretty")): ["expanded"]},
    extra_target_under_test_aspects = [rust_unpretty_aspect],
)

_KINDS = {
    "failure": _failure_test,
    "lint_override": _lint_override_test,
    "observe": _observe_test,
    "renamed": _renamed_test,
    "unpretty": _unpretty_test,
}

_CASES = [
    struct(name = "user", target = "user", kind = "observe", checks = ["crates", "sbom"], crates = _MACROS + ["proc_macro_exec_plain"], mnemonic = "Rustc"),
    struct(name = "doc_test", target = "user_doc_test", kind = "observe", checks = ["crates"], crates = _MACROS + ["proc_macro_exec_plain", "proc_macro_exec_user"], mnemonic = "RustdocTest"),
    struct(name = "test_of_upstream_macro", target = "upstream_macro_test", kind = "observe", checks = ["test_crate", "test_runfiles"], crates = ["proc_macro_exec_macro_only"]),
    struct(name = "test_of_dx_macro", target = "dx_macro_test", kind = "observe", checks = ["test_crate"], crates = ["dx_test_harness", "proc_macro_exec_macro_only"]),
    struct(name = "dx_macro", target = "dx_macro", kind = "observe", checks = ["clippy", "rust_analyzer"]),
    struct(name = "upstream_macro", target = "upstream_macro", kind = "observe", checks = ["clippy", "instrumented", "rust_analyzer", "rust_analyzer_dylib", "upstream_lint"]),
    struct(name = "dx_macro_lint_override", target = "dx_macro", kind = "lint_override", checks = ["clippy_override"]),
    struct(name = "upstream_macro_lint_override", target = "upstream_macro", kind = "lint_override", checks = ["clippy_override"]),
    struct(name = "generated_macro", target = "generated_macro", kind = "observe", checks = ["rust_analyzer_generated", "rustfmt"]),
    struct(name = "unpretty", target = "upstream_macro", kind = "unpretty", checks = ["unpretty"]),
    struct(name = "raw_in_deps", target = "raw_user", kind = "failure", checks = ["fails"], message = "without an exec-configured copy"),
    struct(name = "renamed", target = "upstream_macro__proc_macro", kind = "renamed", checks = ["renamed"], forwarder = "upstream_macro"),
]

def proc_macro_exec_tests(name, size):
    """Declares one analysis test per case of proc macros built in exec, and a suite of them."""
    tests = []
    for case in _CASES:
        test = name + "_" + case.name
        _KINDS[case.kind](
            name = test,
            size = size,
            target_under_test = _FIXTURES + case.target,
            checks = case.checks,
            crates = getattr(case, "crates", []),
            forwarder = getattr(case, "forwarder", ""),
            message = getattr(case, "message", ""),
            mnemonic = getattr(case, "mnemonic", ""),
        )
        tests.append(test)
    native.test_suite(name = name, tests = tests)
