"""The Lua toolchain: one launcher for the target and luac for the exec platform."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")

visibility("private")

def _lua_toolchain_impl(ctx):
    return [platform_common.ToolchainInfo(
        launcher = ctx.executable.launcher,
        launcher_lib = ctx.attr.launcher_lib[CcInfo],
        launcher_runfiles = ctx.attr.launcher[DefaultInfo].default_runfiles,
        luac = ctx.attr.luac[DefaultInfo].files_to_run,
    )]

lua_toolchain = rule(
    implementation = _lua_toolchain_impl,
    doc = "Declares the Lua launcher and the exec luac of one toolchain.",
    attrs = {
        "launcher": attr.label(
            mandatory = True,
            executable = True,
            cfg = "target",
            doc = "Launcher binary that embeds Lua and runs one entry file; built for the target platform.",
        ),
        "launcher_lib": attr.label(
            mandatory = True,
            providers = [CcInfo],
            doc = "The launcher as a library, linked again into programs that use C modules.",
        ),
        "luac": attr.label(
            mandatory = True,
            executable = True,
            cfg = "exec",
            doc = "luac compiler that checks Lua sources at build time; built for the exec platform.",
        ),
    },
)
