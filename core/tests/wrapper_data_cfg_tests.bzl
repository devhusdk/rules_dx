"""Analysis test that a test forwarder builds its data in the upstream configuration."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:platform_key.bzl", "exe_name")
load("//core:wrapper.bzl", "dx_executable_forward_rule", "dx_forward_spec", "dx_language_spec", "dx_wrap_test")
load("//core/quality:sources.bzl", "QualitySourcesInfo")

_FLAG = str(Label("//core/tests:wrapper_data_cfg_flag"))

def _flip_impl(_settings, _attr):
    return {_FLAG: True}

_flip = transition(
    implementation = _flip_impl,
    inputs = [],
    outputs = [_FLAG],
)

def _generated_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.write(out, ctx.label.name)
    return [DefaultInfo(files = depset([out]), runfiles = ctx.runfiles(files = [out]))]

_generated = rule(implementation = _generated_impl)

def _upstream_test_impl(ctx):
    program = ctx.executable._program
    exe = ctx.actions.declare_file(exe_name(ctx.label.name + "_exe", program.extension == "exe"))
    ctx.actions.symlink(output = exe, target_file = program, is_executable = True)
    runfiles = ctx.runfiles(files = [exe] + ctx.files.data).merge(ctx.attr._program[DefaultInfo].default_runfiles)
    return [DefaultInfo(executable = exe, files = depset([exe]), runfiles = runfiles)]

_upstream_test = rule(
    implementation = _upstream_test_impl,
    test = True,
    attrs = {
        "data": attr.label_list(allow_files = True),
        "srcs": attr.label_list(allow_files = True),
        "_program": attr.label(default = Label("//core/tests:wrapper_forward_exit_zero"), executable = True, cfg = "target"),
    },
)

_forward_test = dx_executable_forward_rule(
    dx_language_spec(what = "wrapper_data_cfg", quality_specs = [("text", ["txt"])], allow_files = [".txt"]),
    "test",
    dx_forward_spec(
        provides = [DefaultInfo, QualitySourcesInfo],
        upstream_cfg = _flip,
    ),
)

def _one_copy_test_impl(ctx):
    env = analysistest.begin(ctx)
    runfiles = analysistest.target_under_test(env)[DefaultInfo].default_runfiles.files.to_list()
    copies = [f.path for f in runfiles if f.short_path == ctx.attr.short_path]
    asserts.equals(env, 1, len(copies), "copies of {}: {}".format(ctx.attr.short_path, copies))
    return analysistest.end(env)

_one_copy_test = analysistest.make(
    _one_copy_test_impl,
    attrs = {"short_path": attr.string()},
)

def data_one_copy_test(name, target_under_test, short_path):
    """Asserts the runfiles of target_under_test hold one file at short_path."""
    _one_copy_test(
        name = name,
        size = "small",
        target_under_test = target_under_test,
        short_path = short_path,
    )

def wrapper_data_cfg_tests(name):
    """Declares a test forwarder whose upstream_cfg changes the configuration and checks its runfiles hold one copy of its data."""
    _generated(name = name + "_data", testonly = True)
    dx_wrap_test(
        name = name + "_subject",
        upstream_rule = _upstream_test,
        forward_rule = _forward_test,
        srcs = [],
        testonly = True,
        data = [":" + name + "_data"],
        env = {"DX_DATA": "$(rootpath :{}_data)".format(name)},
    )
    data_one_copy_test(
        name = name,
        target_under_test = ":" + name + "_subject",
        short_path = "{}/{}_data.txt".format(native.package_name(), name),
    )
