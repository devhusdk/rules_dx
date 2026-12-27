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
load(":repos.bzl", "HUB_NAME", "bytecode_fallback_build", "dist_repository_name", "dune_package_build", "hub_build")

visibility(["//ocaml"])

_BYTECODE_CELLS = [
    str(Label("//ocaml/private/toolchain:cell_" + name))
    for name, cell in sorted(OCAML_CELLS.items())
    if "sys" not in cell.emitters
]

def _dune_build(lock, package, by_hand, target = None):
    name = package["name"]
    extra = package.get("extra", {})
    unpinned = extra.get("opam_unpinned", [])
    if unpinned:
        fail("{} {} depends on {}, which {} does not lock".format(name, package["version"], ", ".join(unpinned), lock))
    return dune_package_build(
        name,
        extra.get("opam_libraries", [name.replace("-", "_").replace(".", "_")]),
        str(Label("//ocaml/private/toolchain:dune")),
        str(Label("//ocaml/private:dune.bzl")),
        ["//" + dep for dep in package.get("deps", []) if dep not in by_hand] +
        ["@{}//:{}".format(HUB_NAME, library) for library in extra.get("opam_toolchain", [])],
        extra.get("opam_stubs", []),
        target,
    )

def _dune_files(package):
    name = package["name"]
    return {
        name + "/dune": package["extra"]["opam_dune"],
        name + "/dune-project": "(lang dune 3.0)\n",
        "{0}/{0}.opam".format(name): "opam-version: \"2.0\"\n",
    }

def _declare_packages(mctx, tag, annotations):
    lock = read_lock(mctx, tag)
    picked = {package["name"]: pick_annotation(package["name"], annotations) for package in lock["packages"]}
    by_hand = {
        package["name"]: True
        for package in lock["packages"]
        if package.get("extra", {}).get("opam_manual") and not picked[package["name"]]
    }
    builds = {}
    files = {}
    packages = [package for package in lock["packages"] if package["name"] not in by_hand]
    for package in packages:
        name = package["name"]
        if picked[name]:
            builds[name] = mctx.read(picked[name].build_file).replace("{hub}", tag.name)
            if not getattr(picked[name], "bytecode_only", False):
                continue
            builds[name] = bytecode_fallback_build(name, _dune_build(tag.lock, package, by_hand, name + "_dune"), builds[name], _BYTECODE_CELLS)
        else:
            builds[name] = _dune_build(tag.lock, package, by_hand)
        if "opam_dune" in package.get("extra", {}):
            files.update(_dune_files(package))
    lock_repo(name = tag.name, lock = json.encode(lock | {"packages": packages}), builds = builds, files = files, strip_components = 1)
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
            doc = "Builds one opam package with a BUILD file of yours in place of dune.",
            attrs = {
                "build_file": attr.label(mandatory = True, allow_single_file = True, doc = "BUILD file placed in the package repository. `{hub}` in it becomes the name of the hub the package is declared for."),
                "package": attr.string(mandatory = True, doc = "Opam package name."),
            },
        ),
        "lock": lock_tag,
    },
)
