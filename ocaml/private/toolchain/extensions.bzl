"""The ocaml module extension."""

load("//core:lock_repo.bzl", "lock_repo")
load("//core:module_tags.bzl", "hub_annotations", "unlocked_annotation")
load("//core:pins.bzl", "create_hubs", "lock_tag", "read_lock")
load("//core:repo.bzl", "hub_repo")
load("//ocaml/private/quality:duniverse.bzl", DUNIVERSE_PACKAGES = "PACKAGES", DUNIVERSE_PATCHES = "PATCHES", DUNIVERSE_REPO = "REPO")
load("//ocaml/private/quality:repos.bzl", "dx_ocaml_duniverse")
load(":archives.bzl", "dist_repo")
load(":opam.bzl", "dune_overrides", "native_package_error", "native_packages", "no_cc_libs_reason", "pick_annotation", "unbuilt_message", "with_builtin_dune")
load(":pins.bzl", "OCAML_CELLS", "OCAML_VERSION")
load(":repos.bzl", "HUB_NAME", "bytecode_fallback_build", "dist_repository_name", "dune_package_build", "hub_build", "unbuilt_package_build")

visibility(["//ocaml"])

_BYTECODE_CELLS = [
    str(Label("//ocaml/private/toolchain:cell_" + name))
    for name, cell in sorted(OCAML_CELLS.items())
    if "sys" not in cell.emitters
]

def _dune_build(lock, package, by_hand, native = None, target = None):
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
        {name: str(label) for name, label in native.cc_libs.items()} if native else {},
    )

def _dune_files(package):
    name = package["name"]
    return {
        name + "/dune": package["extra"]["opam_dune"],
        name + "/dune-project": "(lang dune 3.0)\n",
        "{0}/{0}.opam".format(name): "opam-version: \"2.0\"\n",
    }

def _declare_packages(mctx, tag, annotations, native):
    lock = read_lock(mctx, tag)
    picked = {package["name"]: pick_annotation(package["name"], annotations) for package in lock["packages"]}
    locked = [package if picked[package["name"]] else with_builtin_dune(package) for package in lock["packages"]]
    by_hand = {
        package["name"]: True
        for package in locked
        if package.get("extra", {}).get("opam_manual") and not picked[package["name"]]
    }
    builds = {}
    files = {}
    packages = []
    for package in locked:
        name = package["name"]
        message = unbuilt_message(package, tag.name, picked[name], native.get(name))
        packages.append(package | {"archives": []} if message else package)
        if message:
            builds[name] = unbuilt_package_build(name, message)
            continue
        if picked[name]:
            builds[name] = mctx.read(picked[name].build_file).replace("{hub}", tag.name)
            if not getattr(picked[name], "bytecode_only", False):
                continue
            builds[name] = bytecode_fallback_build(name, _dune_build(tag.lock, package, by_hand, target = name + "_dune"), builds[name], _BYTECODE_CELLS)
        else:
            builds[name] = _dune_build(tag.lock, package, by_hand, native.get(name))
        files.update(dune_overrides(name))
        if "opam_dune" in package.get("extra", {}):
            files.update(_dune_files(package))
    lock_repo(name = tag.name, lock = json.encode(lock | {"packages": packages}), builds = builds, files = files, strip_components = 1)
    return {package["name"]: no_cc_libs_reason(picked[package["name"]], package["name"] in by_hand) for package in locked}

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
    native = native_packages(mctx.modules)
    declared = {}

    def create(tag):
        declared[tag.name] = _declare_packages(mctx, tag, annotations[tag.name], native[tag.name])
        return [tag.name]

    metadata = create_hubs(mctx, "opam", create)
    error = unlocked_annotation(mctx.modules, "opam", {package: True for packages in declared.values() for package in packages}) or native_package_error(mctx.modules, declared)
    if error:
        fail(*error)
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
        "native_package": tag_class(
            doc = "Gives one opam package that dune builds the C libraries it needs.",
            attrs = {
                "cc_libs": attr.string_keyed_label_dict(mandatory = True, allow_empty = False, doc = "The cc_library per name the package gives pkg-config, such as `openssl`."),
                "hub": attr.string(mandatory = True, doc = "The `name` of the `lock` tag that locks the package."),
                "package": attr.string(mandatory = True, doc = "Opam package name."),
            },
        ),
    },
)
