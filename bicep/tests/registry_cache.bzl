"""Lays out the files of a registry module as the bicep hub does."""

load("//bicep/private:registry.bzl", "cache_directory")

visibility("private")

def _registry_cache_impl(ctx):
    directory = "%s/home/.bicep/%s/" % (ctx.label.name, cache_directory(ctx.attr.ref))
    files = []
    for src in ctx.files.srcs:
        out = ctx.actions.declare_file(directory + src.basename)
        ctx.actions.symlink(output = out, target_file = src)
        files.append(out)
    return [DefaultInfo(files = depset(files))]

registry_cache = rule(
    implementation = _registry_cache_impl,
    doc = "Places module files where the Bicep CLI caches one registry reference.",
    attrs = {
        "ref": attr.string(doc = "Registry reference of the module.", mandatory = True),
        "srcs": attr.label_list(allow_files = True, doc = "Files the Bicep CLI caches for the module.", mandatory = True),
    },
)
