"""The hex hub: one repository whose packages are the locked Hex releases."""

load("//core:pins.bzl", "lock_problems", "lock_tag")
load("//core/modules:lock_registry.bzl", "LOCK_REGISTRY")
load(":hex_repo.bzl", "hex_repo")

visibility(["//elixir"])

def _hex_impl(mctx):
    for module in mctx.modules:
        for tag in module.tags.lock:
            text = mctx.read(tag.lock)
            lock = json.decode(text)
            problems = lock_problems(lock)
            if problems:
                fail("%s %s" % (tag.lock, "; ".join(problems)))
            hex_repo(
                name = tag.name,
                lock = text,
                manifest = LOCK_REGISTRY["hex"]["manifest"],
            )
    return mctx.extension_metadata(reproducible = True)

hex = module_extension(
    implementation = _hex_impl,
    tag_classes = {"lock": lock_tag},
)
