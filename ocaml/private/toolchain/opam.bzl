"""The built-in opam package annotations."""

load("//core:module_tags.bzl", "root_tags", "unique_tags")

visibility(["//ocaml/tests"])

BUILTIN_ANNOTATIONS = {
    "afl-persistent": struct(build_file = Label("//ocaml/private:afl-persistent.BUILD.bazel")),
    "cmdliner": struct(build_file = Label("//ocaml/private:cmdliner.BUILD.bazel"), bytecode_only = True),
    "crowbar": struct(build_file = Label("//ocaml/private:crowbar.BUILD.bazel")),
}

def pick_annotation(package, annotations):
    """Returns the consumer annotation for a package, else the built-in one, else None."""
    return annotations.get(package) or BUILTIN_ANNOTATIONS.get(package)

def _key(tag):
    return "{} of hub {}".format(tag.package, tag.hub)

def native_packages(modules):
    """Returns the `native_package` tags by package of each `lock` tag's hub, by hub name: the root module's, and for a hub of a dependency also that module's own."""
    root = unique_tags(modules, "opam", "native_package", _key)
    return {
        lock.name: {tag.package: tag for tag in module.tags.native_package + root if tag.hub == lock.name}
        for module in modules
        for lock in module.tags.lock
    }

def native_package_error(modules, builds):
    """Returns the arguments of a `fail` call that shows the root module's first `native_package` tag no dune build can use, or []; `builds` holds the reason a package takes no C libraries, or None, by package of each hub."""
    for tag in root_tags(modules, "native_package"):
        if tag.hub not in builds:
            return ["no opam.lock tag has the name {}; found".format(tag.hub), tag]
        if tag.package not in builds[tag.hub]:
            return ["opam.native_package names {}, which the lock of hub {} does not hold; found".format(tag.package, tag.hub), tag]
        reason = builds[tag.hub][tag.package]
        if reason:
            return ["opam.native_package cannot give {} C libraries, because {}; found".format(tag.package, reason), tag]
    return []

def no_cc_libs_reason(annotation, by_hand):
    """Returns why a package takes no C libraries, else None."""
    if annotation:
        return "{} builds it".format(annotation.build_file)
    return "dune does not build it" if by_hand else None
