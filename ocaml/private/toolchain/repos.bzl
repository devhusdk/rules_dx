"""OCaml toolchain hub and dune package BUILD files."""

load("//core:cell_archive.bzl", "cell_repo")
load("//core:exec_alias_hub.bzl", "exec_alias_hub")
load(":pins.bzl", "OCAML_CELLS")

visibility(["//ocaml/private", "//ocaml/tests"])

HUB_NAME = "dx_ocaml_toolchains"

EXEC_TOOLCHAIN_TYPE = str(Label("//ocaml:exec_toolchain_type"))

EMPTY_DEFAULT_ALIASES = ["stdlib_cmis"]

_NONE = """filegroup(
    name = "none",
    visibility = ["//visibility:public"],
)
"""

CELL_ALIASES = {
    "compiler_libs": "//:compiler_libs",
    "headers": "//:headers",
    "runtime_libs": "//:runtime_libs",
    "stdlib": "//:stdlib",
    "stdlib_cmi": "//:lib/ocaml/stdlib.cmi",
    "stdlib_cmis": "//:stdlib_cmis",
    "str": "//:str",
    "threads": "//:threads",
    "tree": "//:tree",
    "unix": "//:unix",
}

def dist_repository_name(cell):
    """Returns the repository name one cell's OCaml distribution is installed into."""
    return cell_repo(HUB_NAME, cell)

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

def dune_package_build(package, libraries, dune, rule, deps = [], stubs = [], name = None, cc_libs = {}):
    """Returns the BUILD file that builds one dune package of an opam archive."""
    return """load("{rule}", "ocaml_dune_library")

package(default_visibility = ["//visibility:public"])

ocaml_dune_library(
    name = "{name}",
    srcs = glob(["**"], exclude = ["**/BUILD", "**/BUILD.bazel", "**/*:*", "**/*:*/**"]),
    cc_libs = {cc_libs},
    deps = {deps},
    dune = "{dune}",
    libraries = {libraries},
    optional_libraries = {optional},
    package = "{package}",
    stubs = {stubs},
    workspace = "dune-project",
)
""".format(name = name or package, package = package, libraries = repr(libraries), optional = repr(libraries + stubs), stubs = repr(stubs), dune = dune, rule = rule, deps = repr(deps), cc_libs = repr(cc_libs))

def unbuilt_package_build(package, message):
    """Returns the BUILD file of a package the hub cannot build, whose target fails with the message."""
    return """load("{rule}", "ocaml_unbuilt_package")

ocaml_unbuilt_package(
    name = "{package}",
    message = {message},
    tags = ["manual"],
    visibility = ["//visibility:public"],
)
""".format(rule = Label("//ocaml/private:unbuilt_package.bzl"), package = package, message = repr(message))

def bytecode_fallback_build(package, dune_build, by_hand, bytecode_cells):
    """Returns the BUILD file that uses the dune build of a package, and the hand-written one on the cells dune cannot run on."""
    return """{dune_build}
alias(
    name = "{package}",
    actual = select({cases}),
)

{by_hand}""".format(
        package = package,
        dune_build = dune_build,
        by_hand = by_hand,
        cases = repr({cell: ":{}_by_hand".format(package) for cell in bytecode_cells} | {"//conditions:default": ":{}_dune".format(package)}),
    )
