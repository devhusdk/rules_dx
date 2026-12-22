"""The ocaml module extension."""

load("//core:lock_repo.bzl", "lock_repo")
load("//core:pins.bzl", "lock_problems")
load("//core:repo.bzl", "hub_repo")
load(":archives.bzl", "dist_repo")
load(":opam.bzl", "pick_annotation")
load(":pins.bzl", "OCAML_CELLS", "OCAML_VERSION")
load(":repos.bzl", "HUB_NAME", "dist_repository_name", "dune_package_build", "hub_build")

visibility(["//ocaml"])

def _package_build(mctx, tag, package, annotation):
    name = package["name"]
    if annotation and annotation.build_file:
        return mctx.read(annotation.build_file).replace("{hub}", tag.name)
    unpinned = package.get("extra", {}).get("opam_unpinned", [])
    if unpinned:
        fail("{} {} depends on {}, which {} does not lock".format(name, package["version"], ", ".join(unpinned), tag.lock))
    library = annotation.library if annotation and annotation.library else package["provides"][0]
    return dune_package_build(name, library, str(Label("//ocaml/private/toolchain:dune")), str(Label("//ocaml/private:dune.bzl")), package.get("deps", []))

def _declare_packages(mctx, tag, annotations):
    text = mctx.read(tag.lock)
    lock = json.decode(text)
    problems = lock_problems(lock)
    if problems:
        fail("%s %s" % (tag.lock, "; ".join(problems)))
    builds = {}
    for package in lock["packages"]:
        annotation = pick_annotation(package["name"], annotations)
        if annotation and annotation.strip_prefix:
            for archive in package["archives"]:
                archive["strip_prefix"] = annotation.strip_prefix
        builds[package["name"]] = _package_build(mctx, tag, package, annotation)
    lock_repo(name = tag.name, lock = json.encode(lock), builds = builds)

def _ocaml_impl(mctx):
    for name, cell in sorted(OCAML_CELLS.items()):
        dist_repo(
            name = dist_repository_name(name),
            emitters = cell.emitters,
            packages = json.encode(cell.packages),
            version = OCAML_VERSION,
        )
    hub_repo(name = HUB_NAME, files = {"BUILD.bazel": hub_build()})
    return mctx.extension_metadata(reproducible = True)

ocaml = module_extension(
    implementation = _ocaml_impl,
    doc = "Creates the pinned OCaml compilers and the hub of their exec aliases.",
)

def _opam_impl(mctx):
    annotations = {tag.package: tag for module in mctx.modules for tag in module.tags.annotation}
    for module in mctx.modules:
        for tag in module.tags.lock:
            _declare_packages(mctx, tag, annotations)
    return mctx.extension_metadata(reproducible = True)

opam = module_extension(
    implementation = _opam_impl,
    doc = "Creates opam package hubs.",
    tag_classes = {
        "annotation": tag_class(
            doc = "Adjusts how one opam package is built; without a build_file it is built with dune.",
            attrs = {
                "build_file": attr.label(allow_single_file = True, doc = "BUILD file placed in the package repository, for a package not built with dune. `{hub}` in it becomes the name of the hub the package is declared for."),
                "library": attr.string(doc = "The dune library name when it differs from the package name with - and . as _."),
                "package": attr.string(mandatory = True, doc = "Opam package name."),
                "strip_prefix": attr.string(doc = "Archive directory prefix to strip."),
            },
        ),
        "lock": tag_class(
            doc = "Creates a hub repository with one package per entry of an opam lock.",
            attrs = {
                "lock": attr.label(mandatory = True, allow_single_file = [".json"], doc = "The lock file the opam lock step writes."),
                "name": attr.string(mandatory = True, doc = "Hub repository name."),
            },
        ),
    },
)
