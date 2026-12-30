"""The go_command rule: the go command of the resolved Go SDK as one executable."""

load("@platforms//host:constraints.bzl", "HOST_CONSTRAINTS")
load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:rlocation.bzl", "rlocation_path")

visibility("private")

_GO_TOOLCHAIN = "@rules_go//go:toolchain"

def _go_command_impl(ctx):
    sdk = ctx.toolchains[_GO_TOOLCHAIN].sdk
    launcher, _, launcher_runfiles = write_native_launcher(ctx, "\n".join([
        "real_program=" + rlocation_path(ctx, sdk.go),
        "env=GOTOOLCHAIN\tlocal",
        "env_dir=GOROOT\t" + rlocation_path(ctx, sdk.root_file),
    ]) + "\n")
    return [DefaultInfo(
        executable = launcher,
        files = depset([launcher]),
        runfiles = launcher_runfiles.merge(ctx.runfiles(
            files = [sdk.go, sdk.root_file],
            transitive_files = depset(transitive = [sdk.headers, sdk.libs, sdk.srcs, sdk.tools]),
        )),
    )]

go_command = rule(
    implementation = _go_command_impl,
    doc = "Runs the go command of the Go SDK for the host, without building anything with it.",
    executable = True,
    exec_compatible_with = HOST_CONSTRAINTS,
    toolchains = [_GO_TOOLCHAIN],
    attrs = NATIVE_LAUNCHER_ATTRS,
)
