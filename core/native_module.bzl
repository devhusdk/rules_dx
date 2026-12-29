"""Gives a shared library the file name a language runtime imports it by."""

load("@bazel_lib//lib:copy_file.bzl", "COPY_FILE_TOOLCHAINS", "copy_file_action")

visibility([
    "//javascript/private",
    "//python/private",
])

def _native_module_impl(ctx):
    built = ctx.attr.library[DefaultInfo]
    if ctx.attr.linked:
        libraries = [built.files_to_run.executable]
    else:
        libraries = [file for file in built.files.to_list() if file.extension in ["dll", "dylib", "so"]]
    if len(libraries) != 1:
        fail("{}: library {} must build one shared library, such as a rust_shared_library; it builds {}".format(ctx.label, ctx.attr.library.label, libraries))
    windows = ctx.target_platform_has_constraint(ctx.attr._windows[platform_common.ConstraintValueInfo])
    extension = ctx.attr.windows_extension if windows else ctx.attr.extension
    module = ctx.actions.declare_file(ctx.attr.module_name + extension)
    if windows:
        copy_file_action(ctx, libraries[0], module)
    else:
        ctx.actions.symlink(output = module, target_file = libraries[0])
    runfiles = ctx.runfiles([module]).merge(built.default_runfiles)
    return [DefaultInfo(files = depset([module]), runfiles = runfiles)]

native_module = rule(
    implementation = _native_module_impl,
    doc = "Gives one shared library the name module_name with the extension of the target platform. Windows gets a copy, because Node.js there loads the file behind a link, whose .dll name it reads as JavaScript.",
    attrs = {
        "library": attr.label(mandatory = True, doc = "Target that builds the shared library."),
        "linked": attr.bool(doc = "library is a cc_binary with linkshared, whose executable is the shared library."),
        "module_name": attr.string(mandatory = True, doc = "File name of the module without its extension."),
        "extension": attr.string(mandatory = True, doc = "Extension of the module, with its dot."),
        "windows_extension": attr.string(mandatory = True, doc = "Extension of the module on Windows, with its dot."),
        "_windows": attr.label(default = "@platforms//os:windows"),
    },
    toolchains = COPY_FILE_TOOLCHAINS,
)
