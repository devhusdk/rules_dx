"""Module extension that builds one hub of Bicep registry modules per lock tag."""

load("//bicep/private:registry.bzl", "bicep_hub")
load("//core:pins.bzl", "create_hubs", "lock_problems", "lock_tag", "read_lock")

visibility(["//bicep", "//bicep/tests"])

def manifest_problems(lock):
    """Returns why the manifest archives of a decoded dx lock that `lock_problems` accepts cannot be fetched, empty when they can."""
    return lock_problems({"packages": [
        {"archives": [package["extra"]["bicep_manifest"]], "name": package["name"], "version": package["version"]}
        for package in lock["packages"]
        if type(package.get("extra", {}).get("bicep_manifest")) == "dict"
    ], "schema": 1})

def _bicep_impl(mctx):
    def create(tag):
        bicep_hub(name = tag.name, lock = json.encode(read_lock(mctx, tag, manifest_problems)))
        return [tag.name]

    return create_hubs(mctx, "bicep", create)

bicep = module_extension(
    doc = "Builds one hub of Bicep registry modules per lock tag.",
    implementation = _bicep_impl,
    tag_classes = {"lock": lock_tag},
)
