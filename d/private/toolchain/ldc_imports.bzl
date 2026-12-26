"""The ldc_imports rule: the D runtime sources where the config of an LDC beside them looks."""

load("//core/coreutils:defs.bzl", "COREUTILS_TOOLCHAIN_TYPE", "coreutils_copy_tree")

visibility("public")

def _ldc_imports_impl(ctx):
    out = ctx.actions.declare_directory(ctx.attr.out)
    coreutils_copy_tree(ctx, ctx.label.workspace_root + "/import", ctx.files.srcs, out, "DxLdcImports")
    return [DefaultInfo(files = depset([out]))]

ldc_imports = rule(
    implementation = _ldc_imports_impl,
    doc = "Copies the import directory of an LDC archive to one directory.",
    attrs = {
        "out": attr.string(mandatory = True, doc = "Path of the directory, relative to the package."),
        "srcs": attr.label_list(allow_files = True, mandatory = True, doc = "Every file of the import directory."),
    },
    toolchains = [COREUTILS_TOOLCHAIN_TYPE],
)
