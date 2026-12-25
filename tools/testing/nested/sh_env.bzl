"""Hands the sh toolchain's shell to the nested harness as a rustc env file and runfiles."""

load("//core:rlocation.bzl", "rlocation_path")

visibility("private")

_SH_TOOLCHAIN = "@rules_shell//shell:toolchain_type"

def _sh_rustc_env_impl(ctx):
    toolchain = ctx.toolchains[_SH_TOOLCHAIN]
    out = ctx.actions.declare_file(ctx.label.name + ".env")
    shell = toolchain.shell if toolchain else None
    ctx.actions.write(out, "DX_NESTED_SH_TOOLCHAIN_PATH={}\nDX_NESTED_SH_TOOLCHAIN_SHELL={}\n".format(
        toolchain.path if toolchain else "",
        rlocation_path(ctx, shell) if shell else "",
    ))
    return [DefaultInfo(
        files = depset([out]),
        runfiles = toolchain.shell_runfiles if shell else None,
    )]

sh_rustc_env = rule(
    implementation = _sh_rustc_env_impl,
    doc = "Writes the target platform's sh toolchain for rustc_env_files: DX_NESTED_SH_TOOLCHAIN_PATH, its path, and DX_NESTED_SH_TOOLCHAIN_SHELL, the runfiles path of its shell file, each empty when unset. Its runfiles hold that shell.",
    toolchains = [config_common.toolchain_type(_SH_TOOLCHAIN, mandatory = False)],
)
