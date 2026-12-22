"""The ansible hub: one repository whose collections are the locked Galaxy archives."""

load("//core:pins.bzl", "create_hubs", "lock_tag", "read_lock")
load(":collections_repo.bzl", "collections_repo")

visibility(["//ansible"])

def _ansible_impl(mctx):
    def create(tag):
        collections_repo(name = tag.name, lock = json.encode(read_lock(mctx, tag)))
        return [tag.name]

    return create_hubs(mctx, "ansible", create)

ansible = module_extension(
    doc = "Builds one hub of Galaxy collections per lock tag; check time never reaches Galaxy.",
    implementation = _ansible_impl,
    tag_classes = {"lock": lock_tag},
)
