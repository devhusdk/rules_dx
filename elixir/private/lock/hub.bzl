"""The hex hub: one repository whose packages are the locked Hex releases."""

load("//core:pins.bzl", "create_hubs", "lock_tag", "read_lock")
load("//core/modules:lock_registry.bzl", "LOCK_REGISTRY")
load(":hex_repo.bzl", "hex_repo")

visibility(["//elixir"])

def _hex_impl(mctx):
    def create(tag):
        hex_repo(
            name = tag.name,
            lock = json.encode(read_lock(mctx, tag)),
            manifest = LOCK_REGISTRY["hex"]["manifest"],
        )
        return [tag.name]

    return create_hubs(mctx, "hex", create)

hex = module_extension(
    implementation = _hex_impl,
    tag_classes = {"lock": lock_tag},
)
