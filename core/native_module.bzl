"""Gives a shared library the file name a language runtime imports it by."""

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
    ctx.actions.symlink(output = module, target_file = libraries[0])
    runfiles = ctx.runfiles([module]).merge(built.default_runfiles)
    return [DefaultInfo(files = depset([module]), runfiles = runfiles)]

native_module = rule(
    implementation = _native_module_impl,
    doc = "Symlinks one shared library to module_name with the extension of the target platform.",
    attrs = {
        "library": attr.label(mandatory = True, doc = "Target that builds the shared library."),
        "linked": attr.bool(doc = "library is a cc_binary with linkshared, whose executable is the shared library."),
        "module_name": attr.string(mandatory = True, doc = "File name of the module without its extension."),
        "extension": attr.string(mandatory = True, doc = "Extension of the module, with its dot."),
        "windows_extension": attr.string(mandatory = True, doc = "Extension of the module on Windows, with its dot."),
        "_windows": attr.label(default = "@platforms//os:windows"),
    },
)
