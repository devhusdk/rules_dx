"""OCaml toolchain hub and dune package BUILD files."""

load("//core:cell_archive.bzl", "cell_repo")
load("//core:exec_alias_hub.bzl", "exec_alias_hub")
load("//core:toolchain_hub.bzl", "pins_hub")
load(":pins.bzl", "OCAML_CELLS")

visibility(["//core/private", "//ocaml/private", "//ocaml/tests"])

HUB_NAME = "dx_ocaml_toolchains"

EXEC_TOOLCHAIN_TYPE = str(Label("//ocaml:exec_toolchain_type"))

EMITTERS = {
    "sys": struct(
        exec_compatible_with = [],
        target_compatible_with = [str(Label("//ocaml/private/toolchain/platform/executor:sys"))],
    ),
    "vm": struct(
        exec_compatible_with = [],
        target_compatible_with = [str(Label("//ocaml/private/toolchain/platform/executor:vm"))],
    ),
}

EMPTY_DEFAULT_ALIASES = ["stdlib_cmis"]

_NONE = """filegroup(
    name = "none",
    visibility = ["//visibility:public"],
)
"""

CELL_ALIASES = {
    "runtime_libs": "//:runtime_libs",
    "stdlib": "//:stdlib",
    "stdlib_cmi": "//:lib/ocaml/stdlib.cmi",
    "stdlib_cmis": "//:stdlib_cmis",
    "str": "//:str",
    "tree": "//:tree",
    "unix": "//:unix",
}

def dist_repository_name(cell):
    """Returns the repository name one cell's OCaml distribution is installed into."""
    return cell_repo(HUB_NAME, cell)

def toolchains_build():
    """Returns the ocaml package of the dx_toolchains hub: toolchains per cell and emitter."""
    return pins_hub(
        HUB_NAME,
        OCAML_CELLS.keys(),
        str(Label("//ocaml:toolchain_type")),
        "both",
        variants = EMITTERS,
        companion_types = {"profile": str(Label("//ocaml:profile_toolchain_type"))},
        exec_toolchain_type = EXEC_TOOLCHAIN_TYPE,
        target = "vm",
    )

def hub_build():
    """Returns the hub BUILD file: the aliases of the exec cell's OCaml files."""
    return "\n".join([
        exec_alias_hub(
            HUB_NAME,
            OCAML_CELLS.keys(),
            {"ocamlrun": "//:ocamlrun"} | {alias: CELL_ALIASES[alias] for alias in sorted(CELL_ALIASES)},
            "ocaml",
            alias_defaults = {alias: ":none" for alias in EMPTY_DEFAULT_ALIASES},
        ),
        _NONE,
    ])

def dune_package_build(package, library, dune, rule, deps = []):
    """Returns the BUILD file that builds one dune package of an opam archive."""
    return """load("{rule}", "ocaml_dune_library")

package(default_visibility = ["//visibility:public"])

ocaml_dune_library(
    name = "{package}",
    srcs = glob(["**"], exclude = ["**/BUILD", "**/BUILD.bazel"]),
    deps = {deps},
    dune = "{dune}",
    library = "{library}",
    package = "{package}",
    workspace = "dune-project",
)
""".format(package = package, library = library, dune = dune, rule = rule, deps = repr(["//{}".format(d) for d in deps]))
