"""The Windows resource compiler toolchain of llvm-rc, which runs the clang beside it as the preprocessor."""

load("@bazel_tools//tools/res:winsdk_toolchain.bzl", "WindowsResourceCompilerInfo")

visibility("private")

def _llvm_rc_impl(ctx):
    links = []
    for tool in [ctx.file.llvm_rc, ctx.file.clang]:
        link = ctx.actions.declare_file(ctx.label.name + "_bin/" + tool.basename)
        ctx.actions.symlink(output = link, target_file = tool, is_executable = True)
        links.append(link)
    return [DefaultInfo(executable = links[0], files = depset(links))]

llvm_rc = rule(
    implementation = _llvm_rc_impl,
    doc = "Puts llvm-rc and clang in one directory, so an action that runs llvm-rc also gets clang.",
    attrs = {
        "clang": attr.label(doc = "The clang binary.", mandatory = True, allow_single_file = True),
        "llvm_rc": attr.label(doc = "The llvm-rc binary.", mandatory = True, allow_single_file = True),
    },
    executable = True,
)

def _resource_compiler_toolchain_impl(ctx):
    return [platform_common.ToolchainInfo(
        win_rc_info = WindowsResourceCompilerInfo(rc_exe = ctx.attr.compiler[DefaultInfo].files_to_run),
    )]

resource_compiler_toolchain = rule(
    implementation = _resource_compiler_toolchain_impl,
    doc = "Like Bazel's windows_resource_compiler_toolchain, which drops every file of the compiler but its executable.",
    attrs = {
        "compiler": attr.label(doc = "The resource compiler.", mandatory = True, executable = True, cfg = "exec"),
    },
)
