"""The module extension that vendors the crates of pinned Rust-backed sdists."""

load("//core/modules:lock_registry.bzl", "LOCK_REGISTRY")
load(":sdist_cargo_vendor.bzl", "sdist_cargo_vendor_repo")

visibility(["//tools/testing"])

_CARGO_LOCK = LOCK_REGISTRY["cargo"]["lock"]
_UV_LOCK = LOCK_REGISTRY["uv"]["lock"]

_crates = tag_class(
    doc = "One Rust-backed sdist pinned in a " + _UV_LOCK + ".",
    attrs = {
        "cargo_lock_path": attr.string(default = _CARGO_LOCK, doc = "Path of " + _CARGO_LOCK + " inside the sdist."),
        "lock": attr.label(mandatory = True, allow_single_file = True, doc = "The " + _UV_LOCK + " that pins the sdist."),
        "name": attr.string(mandatory = True, doc = "The vendor repository name."),
        "package": attr.string(mandatory = True, doc = "The package name in " + _UV_LOCK + "."),
    },
)

def _ext_impl(module_ctx):
    for mod in module_ctx.modules:
        for tag in mod.tags.crates:
            sdist_cargo_vendor_repo(
                name = tag.name,
                lock = tag.lock,
                package = tag.package,
                cargo_lock_path = tag.cargo_lock_path,
            )
    return module_ctx.extension_metadata(reproducible = True)

sdist_cargo_vendor = module_extension(
    doc = "Vendors a sdist's " + _CARGO_LOCK + " crates so wheel builds never reach crates.io.",
    implementation = _ext_impl,
    tag_classes = {"crates": _crates},
)
