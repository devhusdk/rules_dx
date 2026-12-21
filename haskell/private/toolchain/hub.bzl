"""The GHC toolchain hub: library aliases that select the cell or cross cell running on the host."""

load("//core:cell_archive.bzl", "cell_repo")
load(":pins.bzl", "CELLS", "CROSS_CELLS", "MUSL_CELLS", "qualified_cells")
load(":repos.bzl", "COMMON_LIBRARIES", "cell_matches_host")

visibility(["//haskell/tests"])

HUB_NAME = "dx_haskell_toolchains"

LIBRARIES_PACKAGE = "lib"

_HUB_UNAVAILABLE = """filegroup(
    name = "unavailable",
    target_compatible_with = ["{incompatible}"],
)
"""

_HUB_ALIAS = """alias(
    name = "{name}",
    actual = select({{
{arms}
        "//conditions:default": ":unavailable",
    }}),
)
"""

_LIBRARY = """haskell_toolchain_library(
    name = "{name}",
    target_compatible_with = select({{
{arms}        "//conditions:default": ["{incompatible}"],
    }}),
)
"""

def os_libraries():
    """Returns the sorted libraries that only some cells ship."""
    return sorted({library: True for cell in CELLS.values() for library in cell.os_libraries}.keys())

def alias_repository(cell, host_os = None, host_arch = None):
    """Returns the repository the hub aliases of one target cell select."""
    if host_os == None or cell_matches_host(cell, host_os, host_arch):
        return cell_repo(HUB_NAME, cell)
    for name, cross in sorted(CROSS_CELLS.items()):
        if cross.target == cell and cell_matches_host(cross.host, host_os, host_arch):
            return cell_repo(HUB_NAME, name)
    return cell_repo(HUB_NAME, cell)

def hub_files(cells = CELLS, musl_cells = MUSL_CELLS, host_os = None, host_arch = None):
    """Returns the hub files: an empty root package and the runtime closure aliases under lib."""
    content = []
    arms = []
    all_cells = qualified_cells(musl_cells) + qualified_cells(cells)
    for cell in all_cells:
        info = musl_cells[cell] if cell in musl_cells else cells[cell]
        target = getattr(info, "target_compatible_with", info.exec_compatible_with)
        content.append("config_setting(\n    name = \"{}_platform\",\n    constraint_values = {},\n)\n".format(
            cell,
            repr(target),
        ))
        arms.append("        \":{}_platform\": \"@{}//:{{name}}\",".format(cell, alias_repository(cell, host_os, host_arch)))
    content.append(_HUB_UNAVAILABLE.format(incompatible = Label("@platforms//:incompatible")))
    for name in ["cabal", "ghc_exe", "ghc_files", "gmp", "licenses"]:
        content.append(_HUB_ALIAS.format(name = name, arms = "\n".join(arms).replace("{name}", name)))
    libraries = {name: all_cells for name in COMMON_LIBRARIES}
    for name in os_libraries():
        libraries[name] = [cell for cell in qualified_cells(musl_cells) if name in musl_cells[cell].os_libraries] + [cell for cell in qualified_cells(cells) if name in cells[cell].os_libraries]
    for name, compatible in libraries.items():
        content.append(_LIBRARY.format(name = name, arms = "".join(["        \":{}_platform\": [],\n".format(cell) for cell in compatible]), incompatible = str(Label("@platforms//:incompatible"))))
    return {
        "BUILD.bazel": "",
        LIBRARIES_PACKAGE + "/BUILD.bazel": "load(\"@rules_haskell//haskell:defs.bzl\", \"haskell_toolchain_library\")\n\npackage(default_visibility = [\"//visibility:public\"])\n\n" + "\n".join(content),
    }

def _haskell_hub_impl(rctx):
    rctx.file("REPO.bazel", "")
    for path, content in hub_files(host_os = rctx.os.name, host_arch = rctx.os.arch).items():
        rctx.file(path, content)
    return rctx.repo_metadata(reproducible = False)

haskell_hub = repository_rule(
    implementation = _haskell_hub_impl,
    doc = "Writes the hub of the GHC library aliases, which select the cross cell when only that one runs on the host.",
)
