"""Runs ExUnit suites on the pinned Elixir and OTP through the native launcher."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:platform_key.bzl", "target_is_windows")
load("//core:rlocation.bzl", "rlocation_path")
load("//elixir/private:compile.bzl", "elixir_carry_aspect", "test_app")
load("//elixir/private:providers.bzl", "ElixirTestInfo")
load("//elixir/private/tools:launcher.bzl", "elixir_root_key", "erl_descriptor_lines", "launcher_key")
load("//erlang/private:erl_libs.bzl", "distinct", "erl_libs_roots")
load("//erlang/private:providers.bzl", "ErlangAppInfo", "flat_deps")

visibility("private")

_ELIXIR_TOOLCHAIN_TYPE = Label("//elixir:toolchain_type")

def _package_relative(ctx, path):
    """Returns `path` below the package of this target."""
    return path.removeprefix(ctx.label.package + "/") if ctx.label.package else path

def _stage_path(ctx, f):
    """Returns the path f is staged at: repository-relative in the repository of this target, external/<repo>/... otherwise."""
    if not f.short_path.startswith("../"):
        return f.short_path
    repo, _, path = f.short_path[3:].partition("/")
    return path if repo == ctx.label.repo_name else "external/{}/{}".format(repo, path)

def _ex_unit_test_impl(ctx):
    toolchain = ctx.toolchains[_ELIXIR_TOOLCHAIN_TYPE]
    otp = toolchain.otpinfo
    elixir = toolchain.elixirinfo
    erl_libs = erl_libs_roots(flat_deps([test_app(dep) for dep in ctx.attr.deps]))
    tested = [dep[ElixirTestInfo] for dep in ctx.attr.deps if ElixirTestInfo in dep]
    config_files = depset(transitive = [info.files for info in tested])
    script_lines = ["arg=ex_unit", "arg=--package", "arg=" + ctx.label.package]
    for root in erl_libs.runfiles_roots:
        script_lines += ["arg=--erl-lib", "arg=" + root]
    own = [
        test_app(dep)[ErlangAppInfo]
        for dep in ctx.attr.deps
        if dep.label.workspace_name == ctx.label.workspace_name and dep.label.package == ctx.label.package
    ]
    own_srcs = depset(transitive = [depset(app.srcs) for app in own]).to_list()
    for f in distinct(ctx.files.srcs + ctx.files.data + config_files.to_list() + own_srcs):
        script_lines += ["arg=--stage", "arg=" + _stage_path(ctx, f), "path=" + rlocation_path(ctx, f)]
    for config in distinct([config for info in tested for config in info.configs]):
        script_lines += ["arg=--mix-config", "arg=" + config.env + ":" + _stage_path(ctx, config.entry)]
    for dep in ctx.attr.deps:
        script_lines += ["arg=--app", "arg=" + dep[ErlangAppInfo].app_name]
    for app in own:
        script_lines += ["arg=--mix-app", "arg=" + app.app_name]
    for opt in ctx.attr.elixir_opts:
        if "\n" in opt:
            fail("{}: elixir_opts entries cannot hold a newline: {}".format(ctx.label, repr(opt)))
        script_lines += ["arg=--opt", "arg=" + opt]
    for f in ctx.files.srcs:
        script_lines += ["arg=--require", "arg=" + _package_relative(ctx, _stage_path(ctx, f))]
    lines = erl_descriptor_lines(
        launcher_key(ctx, otp.version_file),
        elixir_root_key(ctx, elixir),
        [],
        rlocation_path(ctx, ctx.file._driver),
        target_is_windows(ctx),
        script_lines,
    )
    launcher, _, launcher_runfiles = write_native_launcher(ctx, "\n".join(lines) + "\n")
    runfiles = launcher_runfiles.merge(ctx.runfiles(
        files = [ctx.file._driver, elixir.launch_root] + ctx.files.srcs + ctx.files.data + own_srcs,
        transitive_files = depset(transitive = [otp.tree, elixir.tree, erl_libs.files, config_files]),
    )).merge_all([target[DefaultInfo].default_runfiles for target in ctx.attr.deps + ctx.attr.data + ctx.attr.tools])
    return [DefaultInfo(executable = launcher, files = depset([launcher]), runfiles = runfiles)]

ex_unit_test = rule(
    implementation = _ex_unit_test_impl,
    doc = "Runs ExUnit test scripts from a copy of their package and fails when the suite runs no tests and excludes none.",
    test = True,
    attrs = dict(NATIVE_LAUNCHER_ATTRS, **{
        "data": attr.label_list(allow_files = True, doc = "Files the tests read, copied next to the scripts."),
        "deps": attr.label_list(providers = [ErlangAppInfo], aspects = [elixir_carry_aspect], doc = "Applications started before the tests."),
        "elixir_opts": attr.string_list(doc = "elixir options before the test scripts."),
        "srcs": attr.label_list(allow_files = [".exs"], mandatory = True, doc = "Test scripts. The files before the first *_test.exs load in order, the rest load together as in mix test."),
        "tools": attr.label_list(cfg = "target", doc = "Programs the tests run, with their runfiles."),
        "_driver": attr.label(default = Label("//elixir/private/tools:elixir_driver.exs"), allow_single_file = True),
    }),
    toolchains = [_ELIXIR_TOOLCHAIN_TYPE],
)
