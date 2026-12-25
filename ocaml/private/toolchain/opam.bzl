"""The built-in opam package annotations and those each hub takes from tags."""

load("//core:module_tags.bzl", "unique_tags")

visibility(["//ocaml/tests"])

BUILTIN_ANNOTATIONS = {
    "afl-persistent": struct(build_file = Label("//ocaml/private:afl-persistent.BUILD.bazel"), library = "", strip_prefix = "ocaml-afl-persistent-1.4"),
    "cmdliner": struct(build_file = Label("//ocaml/private:cmdliner.BUILD.bazel"), library = "", strip_prefix = ""),
    "crowbar": struct(build_file = Label("//ocaml/private:crowbar.BUILD.bazel"), library = "", strip_prefix = ""),
}

def pick_annotation(package, annotations):
    """Returns the consumer annotation for a package, else the built-in one, else None."""
    return annotations.get(package) or BUILTIN_ANNOTATIONS.get(package)

def hub_annotations(modules):
    """Returns the annotations by package of each `lock` tag's hub, by hub name: the root module's, and for a hub of a dependency also that module's own."""
    root = {tag.package: tag for tag in unique_tags(modules, "opam", "annotation", lambda tag: tag.package)}
    return {
        lock.name: {tag.package: tag for tag in module.tags.annotation} | root
        for module in modules
        for lock in module.tags.lock
    }
