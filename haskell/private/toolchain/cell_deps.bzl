"""The deps, tools and flags of a lock package on each platform cell."""

load("//core/modules:platforms.bzl", "EMULATED_BY")
load(":packages.bzl", "TOOLCHAIN_LIBRARIES", "by_name", "repo_name", "sublibrary_target")

visibility(["//haskell/tests"])

def _locked_cell(cell):
    return EMULATED_BY.get(cell, cell)

def planned_cells(package, cells):
    """Returns the cells a lock package is planned for; the lock names them only when they are not all the cells."""
    planned = package.get("extra", {}).get("cabal_platforms", cells)
    return [cell for cell in cells if _locked_cell(cell) in planned]

def _cell_names(package, field, cell):
    extra = package.get("extra", {})
    return extra.get("cabal_" + field, []) + extra.get("cabal_platform_" + field, {}).get(_locked_cell(cell), [])

def _dependency_label(hub, names, name, cell, cells):
    name, _, sublibrary = name.partition(":")
    if name in names and cell in planned_cells(names[name], cells):
        target = sublibrary_target(name, sublibrary) if sublibrary else name
        return "@{}//:{}".format(repo_name(hub, name), target)
    return "{}:{}".format(TOOLCHAIN_LIBRARIES, name)

def _tool_label(hub, tool):
    name, _, exe = tool.partition(":")
    return "@{}//:{}-exe-{}".format(repo_name(hub, name), name, exe)

def tool_labels(hub, package, cells):
    """Returns the executable labels of the build-tool-depends of a package on each cell it is planned for."""
    return {
        cell: sorted([_tool_label(hub, tool) for tool in _cell_names(package, "tools", cell)])
        for cell in planned_cells(package, cells)
    }

def package_flags(package, cells):
    """Returns the Cabal flags of a package that differ from its defaults on each cell it is planned for."""
    return {cell: _cell_names(package, "flags", cell) for cell in planned_cells(package, cells)}

def package_deps(hub, lock, package, cells, field = "deps"):
    """Returns the labels of one dependency field of a package on each cell it is planned for: lock packages, else GHC boot packages."""
    names = by_name(lock)
    return {
        cell: sorted([_dependency_label(hub, names, name, cell, cells) for name in _cell_names(package, field, cell)])
        for cell in planned_cells(package, cells)
    }
