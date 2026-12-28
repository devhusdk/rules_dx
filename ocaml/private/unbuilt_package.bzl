"""The stand-in for an opam package that the hub cannot build."""

load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//ocaml/private/rules:providers.bzl", "OCamlDepsInfo")

visibility("public")

def _fail_with(message):
    fail(message)

def _unbuilt_package_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".unbuilt")
    content = ctx.actions.args()
    content.add_all([ctx.attr.message], map_each = _fail_with)
    ctx.actions.write(out, content, mnemonic = "DxOcamlUnbuiltPackage")
    return [
        DefaultInfo(files = depset([out])),
        OCamlDepsInfo(sigs = depset([out])),
        CcInfo(),
    ]

ocaml_unbuilt_package = rule(
    implementation = _unbuilt_package_impl,
    doc = "An opam package whose action fails with `message`, so only a build of the package or of code that uses it fails.",
    attrs = {
        "message": attr.string(mandatory = True, doc = "Why the package does not build and what to do about it."),
    },
    provides = [CcInfo, DefaultInfo, OCamlDepsInfo],
)
