"""The built-in opam package annotations."""

load("//core:module_tags.bzl", "root_tags", "unique_tags")

visibility(["//ocaml/tests"])

BUILTIN_ANNOTATIONS = {
    "afl-persistent": struct(build_file = Label("//ocaml/private:afl-persistent.BUILD.bazel")),
    "cmdliner": struct(build_file = Label("//ocaml/private:cmdliner.BUILD.bazel"), bytecode_only = True),
    "crowbar": struct(build_file = Label("//ocaml/private:crowbar.BUILD.bazel")),
}

_ZARITH_DUNE = """(rule
 (with-stdout-to
  zarith_version.ml
  (echo "let version = \\"{version}\\"\\n")))

(rule
 (targets c_library_flags.sexp)
 (enabled_if
  (<> %{{os_type}} Win32))
 (action
  (with-stdout-to
   %{{targets}}
   (progn
    (echo "(")
    (run %{{env:PKG_CONFIG=}} --libs gmp)
    (echo ")")))))

(rule
 (targets c_library_flags.sexp)
 (enabled_if
  (= %{{os_type}} Win32))
 (action
  (with-stdout-to
   %{{targets}}
   (echo "(-lgmp)"))))

(library
 (name zarith)
 (public_name zarith)
 (wrapped false)
 (modules zarith_version z q big_int_Z)
 (install_c_headers zarith)
 (foreign_stubs
  (language c)
  (names caml_z)
  (flags
   (:standard -DHAS_GMP)))
 (c_library_flags
  (:include c_library_flags.sexp)))
"""

_BUILTIN_DUNE = {
    "zarith": struct(
        dune = _ZARITH_DUNE,
        key = "gmp",
        library = "GMP",
        stubs = ["zarith_stubs"],
        target = "@gmp//:gmp",
    ),
}

# Why: ppx_deriving's only executable is its ocamlfind preprocessor, which needs findlib, a library dune does not build; rules_dx runs ppx rewriters through ocaml_ppx.
_DUNE_OVERRIDES = {
    "ppx_deriving": {"src/dune": ""},
}

def dune_overrides(name):
    """Returns the dune files by path that rules_dx writes over those of a package."""
    return {name + "/" + path: text for path, text in _DUNE_OVERRIDES.get(name, {}).items()}

def with_builtin_dune(package):
    """Returns the lock entry of a package, with the dune file of rules_dx when it has none and rules_dx knows how dune builds it."""
    builtin = _BUILTIN_DUNE.get(package["name"])
    if not builtin or not package.get("extra", {}).get("opam_manual"):
        return package
    return package | {"extra": {"opam_dune": builtin.dune.format(version = package["version"]), "opam_stubs": builtin.stubs}}

def unbuilt_message(package, hub, annotation, native):
    """Returns why the hub cannot build a package that with_builtin_dune returned and what to do about it, else None."""
    name = package["name"]
    if annotation:
        return None
    if package.get("extra", {}).get("opam_manual"):
        return "The opam package {name} does not build with dune. Write a BUILD file for it and add this to MODULE.bazel:\n\nopam.annotation(\n    build_file = \"//:{name}.BUILD.bazel\",\n    package = \"{name}\",\n)".format(name = name)
    builtin = _BUILTIN_DUNE.get(name)
    if native or not builtin or "opam_dune" not in package.get("extra", {}):
        return None
    return "The opam package {name} needs the C library {library}. Choose a cc_library of it and add this to MODULE.bazel, for example with the {module} module of the Bazel Central Registry:\n\nopam.native_package(\n    cc_libs = {{\"{key}\": \"{target}\"}},\n    hub = \"{hub}\",\n    package = \"{name}\",\n)".format(
        hub = hub,
        key = builtin.key,
        library = builtin.library,
        module = builtin.target.removeprefix("@").partition("//")[0],
        name = name,
        target = builtin.target,
    )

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
