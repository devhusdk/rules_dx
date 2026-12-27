"""mix format on the pinned Elixir and OTP runtimes."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:platform_key.bzl", "target_is_windows")
load(":launcher.bzl", "elixir_descriptor", "elixir_root_key", "launcher_key")

visibility("private")

def _mix_format_impl(ctx):
    otp = ctx.toolchains[Label("//erlang:exec_toolchain_type")].otpinfo
    elixir = ctx.toolchains[Label("//elixir:toolchain_type")].elixirinfo
    otp_key = launcher_key(ctx, otp.version_file)
    elixir_root = elixir_root_key(ctx, elixir)
    descriptor = elixir_descriptor(otp_key, elixir_root, [], elixir_root + "/bin/mix", target_is_windows(ctx), ctx.attr.mix_args, ctx.attr.caller_homes)
    launcher, _, launcher_runfiles = write_native_launcher(ctx, descriptor)
    runfiles = launcher_runfiles.merge(ctx.runfiles([elixir.launch_root], transitive_files = depset(transitive = [otp.tree, elixir.tree])))
    return [DefaultInfo(executable = launcher, files = depset([launcher]), runfiles = runfiles)]

mix_format = rule(
    implementation = _mix_format_impl,
    doc = "Runs mix (format unless mix_args says otherwise) with no user home on the resolved Elixir and OTP.",
    executable = True,
    attrs = dict(NATIVE_LAUNCHER_ATTRS, mix_args = attr.string_list(default = ["format"]), caller_homes = attr.bool(default = False, doc = "Keep the caller's HOME, MIX_HOME and HEX_HOME and leave Hex online. Without MIX_HOME or HEX_HOME, mix uses the folders below HOME.")),
    toolchains = [
        Label("//elixir:toolchain_type"),
        Label("//erlang:exec_toolchain_type"),
    ],
)
