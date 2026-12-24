"""A dependency whose source file is not copied to the output tree."""

load("@aspect_rules_js//js:providers.bzl", "js_info")

visibility("private")

def _uncopied_library_impl(ctx):
    return [js_info(target = ctx.label, transitive_sources = depset([ctx.file.src]))]

uncopied_library = rule(
    implementation = _uncopied_library_impl,
    attrs = {"src": attr.label(allow_single_file = True, mandatory = True)},
)
