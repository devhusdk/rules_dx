"""Exposes npm packages with everything they depend on, for plain Node tools outside Bazel."""

load("@aspect_rules_js//js:providers.bzl", "JsInfo")

visibility("private")

def _npm_packages_impl(ctx):
    return [DefaultInfo(files = ctx.attr.packages[JsInfo].npm_sources)]

npm_packages = rule(
    implementation = _npm_packages_impl,
    attrs = {
        "packages": attr.label(mandatory = True, providers = [JsInfo], doc = "The js_library whose packages to expose."),
    },
    doc = "Builds a linked node_modules folder: the packages of a js_library and their transitive dependencies.",
)
