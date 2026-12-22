"""Module extension for @dx_msys2_sh, the pinned MSYS2 bash as the Windows sh_toolchain when rules_shell supports it."""

visibility(["//core/tests"])

_SHELL_ATTR = '"shell": attr.label('

_BUILD = """load("@rules_shell//shell/toolchains:sh_toolchain.bzl", "sh_toolchain")

sh_toolchain(
    name = "sh",
    launcher = "@bazel_tools//tools/launcher",
    shell = "{bash}",
)

toolchain(
    name = "sh_toolchain",
    target_compatible_with = ["@platforms//os:windows"],
    toolchain = ":sh",
    toolchain_type = "@rules_shell//shell:toolchain_type",
)
"""

def sh_toolchain_build(sh_toolchain_bzl, bash):
    """Returns the hub BUILD file: the toolchain when sh_toolchain has a shell attribute, else no targets."""
    if _SHELL_ATTR not in sh_toolchain_bzl:
        return ""
    return _BUILD.format(bash = bash)

def _dx_msys2_sh_repo_impl(rctx):
    text = rctx.read(Label("@rules_shell//shell/toolchains:sh_toolchain.bzl"))
    rctx.file("BUILD.bazel", sh_toolchain_build(text, str(Label("//core/msys2:bash"))))
    return rctx.repo_metadata(reproducible = True)

_dx_msys2_sh_repo = repository_rule(
    implementation = _dx_msys2_sh_repo_impl,
)

def _dx_msys2_sh_impl(mctx):
    _dx_msys2_sh_repo(name = "dx_msys2_sh")
    return mctx.extension_metadata(reproducible = True)

dx_msys2_sh = module_extension(
    doc = "Creates @dx_msys2_sh, whose Windows sh_toolchain runs the pinned MSYS2 bash from runfiles when rules_shell's sh_toolchain has a shell attribute.",
    implementation = _dx_msys2_sh_impl,
)
