"""The elixir_dump.exs driver on the pinned Elixir and OTP runtimes."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:platform_key.bzl", "target_is_windows")
load("//core:rlocation.bzl", "runfiles_path")
load("//elixir/private/tools:launcher.bzl", "elixir_descriptor", "elixir_root_key", "launcher_key")

visibility("private")

def _elixir_dump_tool_impl(ctx):
    otp = ctx.toolchains[Label("//erlang:exec_toolchain_type")].otpinfo
    elixir = ctx.toolchains[Label("//elixir:toolchain_type")].elixirinfo
    driver = ctx.file.driver
    driver_key = runfiles_path(ctx.workspace_name, driver.short_path)
    descriptor = elixir_descriptor(launcher_key(ctx, otp.version_file), elixir_root_key(ctx, elixir), [], driver_key, target_is_windows(ctx))
    launcher, _, launcher_runfiles = write_native_launcher(ctx, descriptor)
    runfiles = launcher_runfiles.merge(ctx.runfiles(
        files = [driver, elixir.launch_root],
        transitive_files = depset(transitive = [otp.tree, elixir.tree]),
    ))
    return [DefaultInfo(executable = launcher, files = depset([launcher]), runfiles = runfiles)]

elixir_dump_tool = rule(
    implementation = _elixir_dump_tool_impl,
    doc = "Runs the docs dump driver on the pinned Elixir.",
    attrs = dict({
        "driver": attr.label(allow_single_file = [".exs"], mandatory = True, doc = "The elixir_dump.exs file."),
    }, **NATIVE_LAUNCHER_ATTRS),
    executable = True,
    toolchains = [
        Label("//elixir:toolchain_type"),
        Label("//erlang:exec_toolchain_type"),
    ],
)
