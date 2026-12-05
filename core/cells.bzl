"""Per-cell platform settings and compatibility selects, shared by toolchains."""

visibility(["//android/...", "//core/...", "//cuda/...", "//d/...", "//elixir/...", "//erlang/...", "//haskell/...", "//msix/...", "//ocaml/...", "//php/...", "//qt/..."])

_INCOMPATIBLE = Label("@platforms//:incompatible")

def cell_setting(package, cell):
    """Returns the config_setting label that matches one cell."""
    return Label(package + ":cell_" + cell)

def unknown_cells(pinned, cells):
    """Returns the cells that are not pinned."""
    return [cell for cell in cells if cell not in pinned]

def unsupported_constraint(lang):
    """Returns the constraint_value that no platform sets, marking the named language as unsupported."""
    return Label("//core/platforms:" + lang + "_unsupported")

def compat_cases(settings, unsupported = None):
    """Returns the target_compatible_with select cases that accept only the given config settings."""
    default = [_INCOMPATIBLE]
    if unsupported:
        default.append(unsupported_constraint(unsupported))
    return {setting: [] for setting in settings} | {"//conditions:default": default}

def tool_cases(settings, tool, fallback):
    """Returns the select cases that name the tool on the given config settings and the fallback elsewhere."""
    return {setting: tool for setting in settings} | {"//conditions:default": fallback}

def cell_cases(package, cells, unsupported = None, settings = {}):
    """Returns the select cases that accept only the given cells."""
    return compat_cases([settings.get(cell, cell_setting(package, cell)) for cell in sorted(cells)], unsupported)

def cells_compatible_with(pinned, package, cells, unsupported = None, settings = {}):
    """Returns a target_compatible_with select for the given cells."""
    unknown = unknown_cells(pinned, cells)
    if unknown:
        fail("unknown cells: " + ", ".join(unknown))
    return select(cell_cases(package, cells, unsupported, settings))

def cell_settings(name, cells):
    """Declares one config_setting per cell, named name_<cell>."""
    for cell in sorted(cells.keys()):
        native.config_setting(
            name = name + "_" + cell,
            constraint_values = cells[cell].exec_compatible_with,
        )
