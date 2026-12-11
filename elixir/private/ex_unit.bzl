"""Runs ExUnit suites on the pinned Elixir and OTP through the native launcher."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:platform_key.bzl", "target_is_windows")
load("//core:rlocation.bzl", "rlocation_path")
load("//elixir/private/tools:launcher.bzl", "elixir_root_key", "erl_descriptor_lines", "launcher_key")
load("//erlang/private:erl_libs.bzl", "erl_libs_contents", "path_join")
load("//erlang/private:providers.bzl", "ErlangAppInfo", "flat_deps")

_ELIXIR_TOOLCHAIN_TYPE = Label("//elixir:toolchain_type")

def _package_relative(ctx, path):
    """Returns `path` below the package of this target."""
    return path.removeprefix(ctx.label.package + "/") if ctx.label.package else path

def _ex_unit_test_impl(ctx):
    toolchain = ctx.toolchains[_ELIXIR_TOOLCHAIN_TYPE]
    otp = toolchain.otpinfo
    elixir = toolchain.elixirinfo
    deps_dir = ctx.label.name + "_deps"
    erl_libs = erl_libs_contents(ctx, flat_deps(ctx.attr.deps), deps_dir, headers = True)
    script_lines = ["arg=ex_unit", "arg=--package", "arg=" + ctx.label.package]
    for f in ctx.files.srcs + ctx.files.data:
        script_lines += ["arg=--stage", "arg=" + f.path, "path=" + rlocation_path(ctx, f)]
    for opt in ctx.attr.elixir_opts:
        if "\n" in opt:
            fail("{}: elixir_opts entries cannot hold a newline: {}".format(ctx.label, repr(opt)))
        script_lines += ["arg=--opt", "arg=" + opt]
    for f in ctx.files.srcs:
        script_lines += ["arg=--require", "arg=" + _package_relative(ctx, f.path)]
    lines = erl_descriptor_lines(
        launcher_key(ctx, otp.version_file),
        elixir_root_key(ctx, elixir),
        [],
        rlocation_path(ctx, ctx.file._driver),
        target_is_windows(ctx),
        script_lines,
    )
    marker = []
    if erl_libs:
        marker = [ctx.actions.declare_file(path_join(deps_dir, ".erl_libs"))]
        ctx.actions.write(marker[0], "")
        lines.append("env_dir=ERL_LIBS\t" + rlocation_path(ctx, marker[0]))
    launcher, _, launcher_runfiles = write_native_launcher(ctx, "\n".join(lines) + "\n")
    runfiles = launcher_runfiles.merge(ctx.runfiles(
        files = [ctx.file._driver, elixir.launch_root] + ctx.files.srcs + ctx.files.data + erl_libs + marker,
        transitive_files = depset(transitive = [otp.tree, elixir.tree]),
    )).merge_all([tool[DefaultInfo].default_runfiles for tool in ctx.attr.tools])
    return [DefaultInfo(executable = launcher, files = depset([launcher]), runfiles = runfiles)]

ex_unit_test = rule(
    implementation = _ex_unit_test_impl,
    doc = "Runs ExUnit test scripts from a copy of their package and fails when the suite runs no tests and excludes none.",
    test = True,
    attrs = dict(NATIVE_LAUNCHER_ATTRS, **{
        "data": attr.label_list(allow_files = True, doc = "Files the tests read, copied next to the scripts."),
        "deps": attr.label_list(providers = [ErlangAppInfo], doc = "Applications the tests load."),
        "elixir_opts": attr.string_list(doc = "elixir options before the test scripts."),
        "srcs": attr.label_list(allow_files = [".exs"], mandatory = True, doc = "Test scripts, required in order."),
        "tools": attr.label_list(cfg = "target", doc = "Programs the tests run, with their runfiles."),
        "_driver": attr.label(default = Label("//elixir/private/tools:elixir_driver.exs"), allow_single_file = True),
    }),
    toolchains = [_ELIXIR_TOOLCHAIN_TYPE],
)
