"""The ocaml module extension."""

load("//core:lock_repo.bzl", "lock_repo")
load("//core:module_tags.bzl", "hub_annotations", "unlocked_annotation")
load("//core:pins.bzl", "create_hubs", "lock_tag", "read_lock")
load("//core:repo.bzl", "hub_repo")
load("//ocaml/private/quality:duniverse.bzl", DUNIVERSE_PACKAGES = "PACKAGES", DUNIVERSE_PATCHES = "PATCHES", DUNIVERSE_REPO = "REPO")
load("//ocaml/private/quality:repos.bzl", "dx_ocaml_duniverse")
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
    library = annotation.library if annotation and annotation.library else name.replace("-", "_").replace(".", "_")
    return dune_package_build(name, library, str(Label("//ocaml/private/toolchain:dune")), str(Label("//ocaml/private:dune.bzl")), package.get("deps", []))

def _declare_packages(mctx, tag, annotations):
    lock = read_lock(mctx, tag)
    builds = {}
    for package in lock["packages"]:
        annotation = pick_annotation(package["name"], annotations)
        builds[package["name"]] = _package_build(mctx, tag, package, annotation)
    lock_repo(name = tag.name, lock = json.encode(lock), builds = builds, strip_components = 1)
    return builds.keys()

def _ocaml_impl(mctx):
    for name, cell in sorted(OCAML_CELLS.items()):
        dist_repo(
            name = dist_repository_name(name),
            emitters = cell.emitters,
            packages = json.encode(cell.packages),
            version = OCAML_VERSION,
            windows = name.startswith("windows_"),
        )
    hub_repo(name = HUB_NAME, files = {"BUILD.bazel": hub_build()})
    dx_ocaml_duniverse(
        name = DUNIVERSE_REPO,
        packages = json.encode([
            {"dir": package["dir"], "name": package["name"], "sha256": package["sha256"], "url": package["url"]}
            for package in DUNIVERSE_PACKAGES
        ]),
        patches = [Label(patch) for patch in DUNIVERSE_PATCHES],
    )
    return mctx.extension_metadata(reproducible = True)

ocaml = module_extension(
    implementation = _ocaml_impl,
    doc = "Creates the pinned OCaml compilers, the hub of their exec aliases and the sources dune builds the OCaml tools from.",
)

def _opam_impl(mctx):
    annotations = hub_annotations(mctx.modules, "opam")
    packages = {}

    def create(tag):
        for package in _declare_packages(mctx, tag, annotations[tag.name]):
            packages[package] = True
        return [tag.name]

    metadata = create_hubs(mctx, "opam", create)
    unlocked = unlocked_annotation(mctx.modules, "opam", packages)
    if unlocked:
        fail(*unlocked)
    return metadata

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
            },
        ),
        "lock": lock_tag,
    },
)
