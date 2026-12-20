"""The executable target of the prebuilt grpc-java protoc plugin, with the shared libraries its RPATH names."""

visibility("public")

def _prebuilt_plugin_impl(ctx):
    executable = ctx.actions.declare_file(ctx.label.name + "/" + ctx.file.binary.basename)
    ctx.actions.symlink(output = executable, target_file = ctx.file.binary, is_executable = True)
    libs = []
    for lib in ctx.files.libs:
        out = ctx.actions.declare_file("{}/{}/{}".format(ctx.label.name, ctx.attr.lib_dir, lib.basename))
        ctx.actions.symlink(output = out, target_file = lib)
        libs.append(out)
    return [DefaultInfo(
        executable = executable,
        files = depset([executable]),
        runfiles = ctx.runfiles(files = libs),
    )]

prebuilt_plugin = rule(
    implementation = _prebuilt_plugin_impl,
    doc = "Runs a prebuilt plugin binary whose RPATH is $ORIGIN/<lib_dir>, next to the libraries it loads, both where the repository holds them and where a remote executor stages the outputs.",
    attrs = {
        "binary": attr.label(allow_single_file = True, mandatory = True, doc = "The plugin binary."),
        "lib_dir": attr.string(default = "lib", doc = "Directory beside the binary that its RPATH names."),
        "libs": attr.label_list(allow_files = True, doc = "Shared libraries the binary loads from lib_dir."),
    },
    executable = True,
)
