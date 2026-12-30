"""Starts an Elixir application on the pinned Elixir and OTP and keeps it running."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:platform_key.bzl", "target_is_windows")
load("//core:rlocation.bzl", "rlocation_path")
load("//core:wrapper.bzl", "dx_forward_data_attr", "dx_run_env_attrs", "dx_run_environment")
load("//elixir/private:providers.bzl", "ElixirRunInfo")
load("//elixir/private/tools:launcher.bzl", "elixir_root_key", "erl_descriptor_lines", "launcher_key")
load("//erlang/private:erl_libs.bzl", "erl_libs_roots")
load("//erlang/private:providers.bzl", "ErlangAppInfo", "flat_deps")

visibility(["//elixir"])

_ELIXIR_TOOLCHAIN_TYPE = Label("//elixir:toolchain_type")

def _config_lines(ctx, flag, env, f):
    """Returns the descriptor items of one configuration file: its environment, its path in the workspace or an empty one, and its runfile."""
    in_workspace = f.is_source and f.owner.repo_name == ""
    return ["arg=" + flag, "arg=" + env, "arg=" + (f.short_path if in_workspace else ""), "path=" + rlocation_path(ctx, f)]

def _elixir_binary_impl(ctx):
    toolchain = ctx.toolchains[_ELIXIR_TOOLCHAIN_TYPE]
    otp = toolchain.otpinfo
    elixir = toolchain.elixirinfo
    run = ctx.attr.app[ElixirRunInfo]
    erl_libs = erl_libs_roots(flat_deps([ctx.attr.app]))
    script_lines = ["arg=--package", "arg=" + ctx.label.package, "arg=--app", "arg=" + ctx.attr.app[ErlangAppInfo].app_name]
    for root in erl_libs.runfiles_roots:
        script_lines += ["arg=--erl-lib", "path=" + root]
    for config in run.configs:
        script_lines += _config_lines(ctx, "--config", config.env, config.entry)
    if ctx.file.runtime_config:
        script_lines += _config_lines(ctx, "--runtime-config", run.env, ctx.file.runtime_config)
    lines = erl_descriptor_lines(
        launcher_key(ctx, otp.version_file),
        elixir_root_key(ctx, elixir),
        [],
        rlocation_path(ctx, ctx.file._driver),
        target_is_windows(ctx),
        script_lines + ["arg=--"],
    )
    launcher, _, launcher_runfiles = write_native_launcher(ctx, "\n".join(lines) + "\n")
    runfiles = launcher_runfiles.merge(ctx.runfiles(
        files = [ctx.file._driver, elixir.launch_root] + ctx.files.runtime_config + ctx.files.data,
        transitive_files = depset(transitive = [otp.tree, elixir.tree, erl_libs.files, run.files]),
    )).merge_all([target[DefaultInfo].default_runfiles for target in [ctx.attr.app] + ctx.attr.data])
    return [
        DefaultInfo(executable = launcher, files = depset([launcher]), runfiles = runfiles),
        dx_run_environment(ctx, None),
    ]

elixir_binary = rule(
    implementation = _elixir_binary_impl,
    doc = "Starts one elixir_app with its dependencies and runs until the application stops, like mix run --no-halt.",
    executable = True,
    attrs = NATIVE_LAUNCHER_ATTRS | dx_forward_data_attr() | dx_run_env_attrs() | {
        "app": attr.label(mandatory = True, providers = [[ErlangAppInfo, ElixirRunInfo]], doc = "The elixir_app to start."),
        "runtime_config": attr.label(allow_single_file = [".exs"], doc = "The config/runtime.exs, read at each start after the mix_config of the apps."),
        "_driver": attr.label(default = Label("//elixir/private/tools:binary_driver.exs"), allow_single_file = True),
    },
    toolchains = [_ELIXIR_TOOLCHAIN_TYPE],
)
