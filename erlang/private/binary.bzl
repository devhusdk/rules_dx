"""Starts an Erlang application on the pinned OTP and keeps it running."""

load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:platform_key.bzl", "target_is_windows")
load("//core:rlocation.bzl", "rlocation_path", "runfiles_path")
load("//core:wrapper.bzl", "dx_forward_data_attr", "dx_run_env_attrs", "dx_run_environment")
load(":erl_libs.bzl", "erl_libs_roots", "path_join")
load(":launch.bzl", "otp_launch_descriptor")
load(":providers.bzl", "ErlangAppInfo", "flat_deps")

visibility(["//erlang"])

_RUNTIME_TOOLCHAIN_TYPE = Label("//erlang:toolchain_type")

_START = " ".join([
    "{ok, [[App, Package]]} = init:get_argument(dx_start),",
    "case os:getenv(\"BUILD_WORKSPACE_DIRECTORY\") of",
    "false -> ok;",
    "Workspace -> ok = file:set_cwd(filename:join(Workspace, Package))",
    "end,",
    "case application:ensure_all_started(list_to_atom(App), permanent) of",
    "{ok, _} -> ok;",
    "{error, {Failed, Reason}} ->",
    "io:format(standard_error, \"Could not start application ~ts: ~tp~n\", [Failed, Reason]),",
    "halt(1)",
    "end.",
])

def _erlang_binary_impl(ctx):
    otp = ctx.toolchains[_RUNTIME_TOOLCHAIN_TYPE].otpinfo
    version_key = runfiles_path(ctx.workspace_name, otp.version_file.short_path)
    apps = flat_deps([ctx.attr.app])
    lines = ["arg=-noshell"]
    for app in apps:
        info = app[ErlangAppInfo]
        if info.lib_root:
            lines += ["arg=-pa", "path=" + path_join(info.lib_runfiles_root, info.app_name, "ebin")]
    if ctx.file.sys_config:
        lines += ["arg=-config", "path=" + rlocation_path(ctx, ctx.file.sys_config)]
    lines += ["arg=" + arg for arg in ["-dx_start", ctx.attr.app[ErlangAppInfo].app_name, ctx.label.package or ".", "-eval", _START, "-extra"]]
    descriptor = otp_launch_descriptor(version_key.rpartition("/")[0], "erl", None, target_is_windows(ctx), version_key) + "\n".join(lines) + "\n"
    launcher, _, launcher_runfiles = write_native_launcher(ctx, descriptor)
    runfiles = launcher_runfiles.merge(ctx.runfiles(
        files = [otp.version_file] + ctx.files.sys_config + ctx.files.data,
        transitive_files = depset(transitive = [otp.tree, erl_libs_roots(apps).files]),
    )).merge_all([target[DefaultInfo].default_runfiles for target in [ctx.attr.app] + ctx.attr.data])
    return [
        DefaultInfo(executable = launcher, files = depset([launcher]), runfiles = runfiles),
        dx_run_environment(ctx, None),
    ]

erlang_binary = rule(
    implementation = _erlang_binary_impl,
    doc = "Starts one erlang_app with its dependencies and runs until the application stops, like rebar3 shell without the shell.",
    executable = True,
    attrs = NATIVE_LAUNCHER_ATTRS | dx_forward_data_attr() | dx_run_env_attrs() | {
        "app": attr.label(mandatory = True, providers = [ErlangAppInfo], doc = "The erlang_app to start."),
        "sys_config": attr.label(allow_single_file = [".config"], doc = "The sys.config that sets the environment of the applications."),
    },
    toolchains = [_RUNTIME_TOOLCHAIN_TYPE],
)
