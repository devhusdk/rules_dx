"""Elixir driver scripts on the pinned Elixir and OTP runtimes."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:platform_key.bzl", "target_is_windows")
load("//core:rlocation.bzl", "runfiles_path")
load("//erlang:defs.bzl", "ErlangAppInfo")
load(":launcher.bzl", "elixir_descriptor", "elixir_root_key", "launcher_key")

visibility([
    "//elixir/private/tools/import",
    "//tools/docs/elixir",
])

def _elixir_driver_impl(ctx):
    otp = ctx.toolchains[Label("//erlang:exec_toolchain_type")].otpinfo
    elixir = ctx.toolchains[Label("//elixir:toolchain_type")].elixirinfo
    apps = {}
    for app in ctx.attr.apps:
        apps[app[ErlangAppInfo].app_name] = app[ErlangAppInfo]
        for dep in app[ErlangAppInfo].deps:
            apps[dep[ErlangAppInfo].app_name] = dep[ErlangAppInfo]

    apps.pop("elixir", None)
    ebins = []
    files = []
    for name in sorted(apps):
        for beam in apps[name].beam:
            ebins.append(runfiles_path(ctx.workspace_name, beam.short_path))
            files.append(beam)
    driver = ctx.file.driver
    otp_key = launcher_key(ctx, otp.version_file)
    driver_key = runfiles_path(ctx.workspace_name, driver.short_path)
    launcher, _, launcher_runfiles = write_native_launcher(ctx, elixir_descriptor(otp_key, elixir_root_key(ctx, elixir), ebins, driver_key, target_is_windows(ctx)))
    runfiles = launcher_runfiles.merge(ctx.runfiles(
        files = [driver, elixir.launch_root] + files,
        transitive_files = depset(transitive = [otp.tree, elixir.tree]),
    ))
    return [DefaultInfo(executable = launcher, files = depset([launcher]), runfiles = runfiles)]

elixir_driver = rule(
    implementation = _elixir_driver_impl,
    doc = "Runs one driver script, with apps on its code path, with no user home.",
    attrs = dict({
        "apps": attr.label_list(providers = [ErlangAppInfo], doc = "Apps on the code path of the driver, with their dependencies."),
        "driver": attr.label(allow_single_file = [".exs"], mandatory = True, doc = "Driver script."),
    }, **NATIVE_LAUNCHER_ATTRS),
    executable = True,
    toolchains = [
        Label("//elixir:toolchain_type"),
        Label("//erlang:exec_toolchain_type"),
    ],
)
