"""The hex hub: one repository whose packages are the locked Hex releases."""

load("//core:module_tags.bzl", "hub_annotations", "unlocked_annotation")
load("//core:pins.bzl", "create_hubs", "lock_tag", "read_lock")
load("//core/modules:lock_registry.bzl", "LOCK_REGISTRY")
load(":hex_repo.bzl", "hex_repo")

visibility(["//elixir"])

def _hex_impl(mctx):
    annotations = hub_annotations(mctx.modules, "hex")
    packages = {}

    def create(tag):
        lock = read_lock(mctx, tag)
        locked = {package["name"]: True for package in lock["packages"]}
        packages.update(locked)
        hex_repo(
            name = tag.name,
            build_files = {package: annotation.build_file for package, annotation in annotations[tag.name].items() if package in locked},
            lock = json.encode(lock),
            manifest = LOCK_REGISTRY["hex"]["manifest"],
        )
        return [tag.name]

    metadata = create_hubs(mctx, "hex", create)
    unlocked = unlocked_annotation(mctx.modules, "hex", packages)
    if unlocked:
        fail(*unlocked)
    return metadata

hex = module_extension(
    implementation = _hex_impl,
    tag_classes = {
        "annotation": tag_class(
            doc = "Builds one locked Hex package with your own BUILD file.",
            attrs = {
                "build_file": attr.label(mandatory = True, allow_single_file = True, doc = "BUILD file placed in the folder of the package."),
                "package": attr.string(mandatory = True, doc = "Hex package name."),
            },
        ),
        "lock": lock_tag,
    },
)
