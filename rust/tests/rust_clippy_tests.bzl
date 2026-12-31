"""Tests of the dx clippy aspect."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_rust//rust:defs.bzl", "rust_clippy_aspect", "rust_common")
load("@rules_rust//rust/private:clippy.bzl", "nearest_clippy_config")
load("//core:msvc_crt.bzl", "MSVC_STATIC_CRT_CONFIG")
load("//core/quality/testdata:request_args.bzl", "check_unsafe_runs")
load("//core/testing:defs.bzl", "expect_equal", "skip_notes_test", "starlark_test", "target_test")
load("//rust/private/quality:rust.bzl", "real_rust_lint_aspect")
load("//rust/private/quality:rust_clippy.bzl", "ALLOW_UNSAFE_CODE", "DxClippyInfo", "UNUSED_CRATE_DEPENDENCIES", "dx_clippy_aspect", "test_crate_flags")
load("//tools/testing:action_replay.bzl", "AspectReplayInfo", "replay_aspect_requiring")

visibility(["//rust/tests/conformance", "//rust/tests/fixtures/checks", "//rust/tests/fixtures/clippy_graph", "//rust/tests/fixtures/clippy_long_type", "//rust/tests/fixtures/native_call", "//rust/tests/fixtures/nearest_clippy"])

def _clippy_out_dir_test_impl(env, target):
    actions = target.actions
    clippy = [a for a in actions if a.mnemonic == "Clippy"]
    asserts.equals(env, 1, len(clippy), "want one Clippy action")
    crate_dirs = [f.dirname for a in actions if a.mnemonic in ["Rustc", "RustcMetadata"] for f in a.outputs.to_list()]
    asserts.true(env, len(crate_dirs) > 0, "no Rustc or RustcMetadata outputs")
    if len(clippy) == 1:
        out_dirs = [arg[len("--out-dir="):] for arg in clippy[0].argv if arg.startswith("--out-dir=")]
        asserts.equals(env, 1, len(out_dirs), "want one --out-dir: %s" % clippy[0].argv)
        if len(out_dirs) == 1:
            asserts.false(env, out_dirs[0] in crate_dirs, "Clippy writes its .rmeta beside the crate outputs in " + out_dirs[0])

clippy_out_dir_test = target_test(
    _clippy_out_dir_test_impl,
    config_settings = {
        str(Label("@rules_rust//rust/settings:pipelined_compilation")): True,
    },
    extra_target_under_test_aspects = [dx_clippy_aspect],
)

def _delegated_clippy_lint_test_impl(env, target):
    actions = target.actions
    quality = [a for a in actions if a.mnemonic.startswith("DxRealQuality") or a.mnemonic.startswith("DxQuality")]
    asserts.equals(env, ["DxQualityParse", "DxQualityParse"], [a.mnemonic for a in quality], "a delegated Clippy lint shard is one safe and one unsafe action, not a split plan, exec and parse")
    check_unsafe_runs(env, target, "clippy")
    diagnostics = target[DxClippyInfo].diagnostics
    asserts.true(env, len(diagnostics) > 0, "Clippy reports no diagnostics, so the shard is not delegated")
    for action in quality:
        inputs = action.inputs.to_list()
        unread = [f.path for f in diagnostics if f not in inputs]
        asserts.equals(env, [], unread, "the lint shard does not read the Clippy diagnostics")

delegated_clippy_lint_test = target_test(
    _delegated_clippy_lint_test_impl,
    extra_target_under_test_aspects = [real_rust_lint_aspect],
)

clippy_notes_test = skip_notes_test(real_rust_lint_aspect)

def _clippy_unsafe_code_test_impl(ctx):
    env = analysistest.begin(ctx)
    clippy = [a for a in analysistest.target_under_test(env).actions if a.mnemonic == "Clippy"]
    asserts.equals(env, 1, len(clippy), "want one Clippy action")
    if len(clippy) == 1:
        asserts.equals(env, ctx.attr.allowed, ALLOW_UNSAFE_CODE in clippy[0].argv, "%s in %s" % (ALLOW_UNSAFE_CODE, clippy[0].argv))
    return analysistest.end(env)

clippy_unsafe_code_test = analysistest.make(
    _clippy_unsafe_code_test_impl,
    attrs = {"allowed": attr.bool(doc = "Whether the crate under test sets allow_unsafe_code.")},
    extra_target_under_test_aspects = [dx_clippy_aspect],
)

_LINT_FLAGS = {
    "//rust/private/quality:shipped_clippy_flags": ["-Dclippy::panic", "-Dclippy::todo"],
    "@rules_rust//rust/settings:clippy_flag": ["-Wclippy::exit", "-Wclippy::use_self"],
    "@rules_rust//rust/settings:clippy_flags": ["-Dclippy::unwrap_used", "-Dclippy::try_err"],
}

def _clippy_lint_flags_test_impl(ctx):
    env = analysistest.begin(ctx)
    clippy = [a for a in analysistest.target_under_test(env).actions if a.mnemonic == "Clippy"]
    asserts.equals(env, 1, len(clippy), "want one Clippy action")
    if len(clippy) == 1:
        given = [flag for flags in _LINT_FLAGS.values() for flag in flags]
        asserts.equals(env, ctx.attr.flags, [arg for arg in clippy[0].argv if arg in given], "the lint flags of the Clippy action")
    return analysistest.end(env)

clippy_lint_flags_test = analysistest.make(
    _clippy_lint_flags_test_impl,
    attrs = {"flags": attr.string_list(doc = "The flags in _LINT_FLAGS the Clippy of the crate under test gets, in order.")},
    config_settings = {str(Label(setting)): flags for setting, flags in _LINT_FLAGS.items()},
    extra_target_under_test_aspects = [dx_clippy_aspect],
)

def _clippy_unused_dependencies_test_impl(ctx):
    env = analysistest.begin(ctx)
    clippy = [a for a in analysistest.target_under_test(env).actions if a.mnemonic == "Clippy"]
    asserts.equals(env, 1, len(clippy), "want one Clippy action")
    if len(clippy) == 1:
        asserts.equals(env, ctx.attr.forced, UNUSED_CRATE_DEPENDENCIES in clippy[0].argv, "%s in %s" % (UNUSED_CRATE_DEPENDENCIES, clippy[0].argv))
    return analysistest.end(env)

clippy_unused_dependencies_test = analysistest.make(
    _clippy_unused_dependencies_test_impl,
    attrs = {"forced": attr.bool(doc = "Whether the crate under test has to use every dependency it names.")},
    extra_target_under_test_aspects = [dx_clippy_aspect],
)

def linked_config(path):
    """Returns the path at which Clippy reads the nested config at a workspace path."""
    return Label("@dx_workspace//:BUILD.bazel").workspace_root + "/" + path

def _clippy_config_test_impl(ctx):
    env = analysistest.begin(ctx)
    clippy = [a for a in analysistest.target_under_test(env).actions if a.mnemonic == "Clippy"]
    configs = [[a.argv[i + 1] for i, arg in enumerate(a.argv) if arg == "--remap-canonical-path"] for a in clippy]
    asserts.equals(env, [[ctx.attr.config]] * 2 if ctx.attr.config else [], configs, "the config of the Clippy action of dx check and of the editor")
    dirs = [arg.partition("clippy_conf_dir=")[2] for a in clippy for arg in a.argv if arg.startswith("clippy_conf_dir=")]
    asserts.equals(env, [ctx.attr.config.rpartition("/")[0]] * 2 if ctx.attr.config else [], dirs, "the folder Clippy looks for its config in")
    return analysistest.end(env)

clippy_config_test = analysistest.make(
    _clippy_config_test_impl,
    attrs = {"config": attr.string(doc = "The path of the config Clippy checks the crate under test with; empty when Clippy does not run.")},
    config_settings = {str(Label("@rules_rust//rust/settings:clippy.toml")): str(Label("//rust/tests/fixtures/nearest_clippy:global/clippy.toml"))},
    extra_target_under_test_aspects = [dx_clippy_aspect, rust_clippy_aspect],
)

_clippy_replay_aspect = replay_aspect_requiring(dx_clippy_aspect)

def _clippy_diagnostics_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".json")
    ctx.actions.run_shell(
        inputs = ctx.attr.dep[DxClippyInfo].diagnostics,
        outputs = [out],
        command = "sed 's/-ST-[0-9a-f]*//g' \"$1\" > \"$2\"",
        arguments = [ctx.attr.dep[DxClippyInfo].diagnostics[0].path, out.path],
        mnemonic = "ClippyDiagnostics",
    )
    return [
        DefaultInfo(files = depset([out])),
        ctx.attr.dep[AspectReplayInfo],
    ]

clippy_diagnostics = rule(
    implementation = _clippy_diagnostics_impl,
    doc = "Exposes the dx clippy diagnostics of dep without the configuration hash in its paths.",
    attrs = {"dep": attr.label(aspects = [_clippy_replay_aspect], mandatory = True)},
)

def rust_clippy_test_suite(name, size = "small"):
    """Declares the unit tests of the clippy test crate flags."""
    kept = ["-Dclippy::todo", "-Dunsafe_op_in_unsafe_fn", "-Dunused_must_use", "-Dwarnings", "--cap-lints=warn"]
    starlark_test(
        name = name,
        mode = "unit",
        size = size,
        checks = [
            expect_equal(
                "test crates drop the exempt lints",
                test_crate_flags([
                    "-Dclippy::unwrap_used",
                    "--deny=clippy::expect_used",
                    "-Wclippy::panic",
                    "--force-warn=clippy::unwrap-in-result",
                    "-Fclippy::indexing_slicing",
                ]),
                [],
            ),
            expect_equal("test crates keep the other lints", test_crate_flags(kept), kept),
            expect_equal(
                "a crate takes the config of the nearest folder at or above it",
                [nearest_clippy_config(folder, {"a": 1, "a/b/c": 2}) for folder in ["a", "a/b", "a/b/c", "a/b/c/d/e", "ab", ""]],
                [1, 1, 2, 2, None, None],
            ),
        ],
    )

def _clippy_linker_inputs_test_impl(ctx):
    env = analysistest.begin(ctx)
    actions = analysistest.target_under_test(env).actions
    clippy = [a for a in actions if a.mnemonic == "Clippy"]
    asserts.equals(env, 1, len(clippy), "want one Clippy action")
    native = ctx.attr.native.label
    linked = [f for a in actions if a.mnemonic == "Rustc" for f in a.inputs.to_list() if f.owner == native]
    asserts.true(env, len(linked) > 0, "the Rustc action links no output of %s" % native)
    if len(clippy) == 1:
        staged = [f.path for f in clippy[0].inputs.to_list() if f.owner == native]
        asserts.equals(env, [], staged, "Clippy stages linker inputs of %s" % native)
    return analysistest.end(env)

clippy_linker_inputs_test = analysistest.make(
    _clippy_linker_inputs_test_impl,
    attrs = {"native": attr.label(doc = "A native library the crate under test links.")},
    config_settings = MSVC_STATIC_CRT_CONFIG,
    extra_target_under_test_aspects = [dx_clippy_aspect],
)

def _variant_metadata(infos):
    """Returns the .rmeta of every library Clippy writes one for in infos and their dependencies, by crate owner."""
    found = {}
    seen = {}
    pending = list(infos.items())
    for _ in range(1000):
        if not pending:
            break
        owner, info = pending.pop()
        if owner in seen:
            continue
        seen[owner] = True
        pending.extend(info.deps.items())
        if info.variant:
            found[owner] = info.variant.crate_info.metadata
    return found

def _clippy_graph_test_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    clippy = [a for a in target.actions if a.mnemonic == "Clippy"]
    asserts.equals(env, 1, len(clippy), "want one Clippy action")
    if len(clippy) != 1:
        return analysistest.end(env)
    inputs = clippy[0].inputs.to_list()
    info = target[DxClippyInfo]
    variants = _variant_metadata(info.deps)
    want = [dep.label for dep in ctx.attr.clippy_metadata]
    for dep in target[rust_common.crate_info].deps.to_list():
        if not dep.crate_info or dep.crate_info.owner.workspace_name:
            continue
        plain = dep.crate_info.metadata or dep.crate_info.output
        if dep.crate_info.owner in want:
            asserts.true(env, dep.crate_info.owner in variants, "%s writes no Clippy metadata" % dep.crate_info.owner)
            asserts.true(env, variants.get(dep.crate_info.owner) in inputs, "Clippy does not read the Clippy metadata of %s" % dep.crate_info.owner)
            asserts.false(env, plain in inputs, "Clippy reads the rustc metadata of %s" % dep.crate_info.owner)
        else:
            asserts.true(env, plain in inputs, "Clippy does not read the rustc metadata of %s" % dep.crate_info.owner)
    if not want:
        read = [f.path for f in variants.values() if f in inputs]
        asserts.equals(env, [], read, "Clippy mixes Clippy metadata with rustc metadata built against other copies of it")
    asserts.equals(env, ctx.attr.writes_metadata, info.variant != None, "whether Clippy writes metadata")
    if info.variant:
        asserts.true(env, info.variant.crate_info.metadata in clippy[0].outputs.to_list(), "Clippy does not write the metadata it provides")
    return analysistest.end(env)

clippy_graph_test = analysistest.make(
    _clippy_graph_test_impl,
    attrs = {
        "clippy_metadata": attr.label_list(doc = "The workspace libraries whose Clippy metadata the Clippy of the crate under test reads; it reads the rustc metadata of the others."),
        "writes_metadata": attr.bool(doc = "Whether the Clippy of the crate under test writes metadata for its dependents."),
    },
    extra_target_under_test_aspects = [dx_clippy_aspect],
)

def _lint_shares_clippy_test_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    linked = target[OutputGroupInfo].clippy_diagnostics.to_list()
    read = [f.path for a in target.actions if a.mnemonic == "Symlink" and a.outputs.to_list()[0] in linked for f in a.inputs.to_list()]
    want = [f.path for f in ctx.attr.crate[DxClippyInfo].diagnostics]
    asserts.equals(env, want, read, "the lint test does not read the diagnostics of the Clippy that dx lint runs")
    return analysistest.end(env)

lint_shares_clippy_test = analysistest.make(
    _lint_shares_clippy_test_impl,
    attrs = {"crate": attr.label(doc = "The crate the lint test under test lints.", aspects = [dx_clippy_aspect])},
)
