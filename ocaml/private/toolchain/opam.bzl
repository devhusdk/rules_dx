"""The built-in opam package annotations."""

visibility(["//ocaml/tests"])

BUILTIN_ANNOTATIONS = {
    "afl-persistent": struct(build_file = Label("//ocaml/private:afl-persistent.BUILD.bazel")),
    "cmdliner": struct(build_file = Label("//ocaml/private:cmdliner.BUILD.bazel"), bytecode_only = True),
    "crowbar": struct(build_file = Label("//ocaml/private:crowbar.BUILD.bazel")),
}

def pick_annotation(package, annotations):
    """Returns the consumer annotation for a package, else the built-in one, else None."""
    return annotations.get(package) or BUILTIN_ANNOTATIONS.get(package)
