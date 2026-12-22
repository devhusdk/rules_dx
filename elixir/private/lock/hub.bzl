"""The hex hub: one repository whose packages are the locked Hex releases."""

load("//core:pins.bzl", "lock_tag", "read_lock")
load("//core/modules:lock_registry.bzl", "LOCK_REGISTRY")
load(":hex_repo.bzl", "hex_repo")

visibility(["//elixir"])

def _hex_impl(mctx):
    for module in mctx.modules:
        for tag in module.tags.lock:
            hex_repo(
                name = tag.name,
                lock = json.encode(read_lock(mctx, tag)),
                manifest = LOCK_REGISTRY["hex"]["manifest"],
            )
    return mctx.extension_metadata(reproducible = True)

hex = module_extension(
    implementation = _hex_impl,
    tag_classes = {"lock": lock_tag},
)
