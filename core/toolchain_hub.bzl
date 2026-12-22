"""Toolchain hub BUILD file renderers; kept apart from //core:toolchain.bzl, whose test checks pull in test helpers a repository rule must not load."""

load("//core/private:toolchain_target.bzl", _toolchain_target = "toolchain_target")
load(":cell_archive.bzl", "cell_repo")
load(":platform_table.bzl", "platform_constraints", "platform_key")

visibility("//...")

toolchain_target = _toolchain_target

def _exec_constraints(cells, os_constraints, cell_constraints):
    return {
        cell: platform_constraints(cell) + os_constraints.get(platform_key(cell)[0], [])
        for cell in cells
        if cell not in cell_constraints
    } | {cell: cell_constraints[cell].exec_compatible_with for cell in cells if cell in cell_constraints}

def exec_alias_hub(name, cells, exec_aliases, os_constraints = {}, alias_defaults = {}, repository = None, cell_constraints = {}, served_by = {}):
    """Returns an alias per exec_aliases target selecting the exec platform cell."""
    serving = {cell: cell for cell in cells} | served_by
    cells = serving.keys()
    constraints = _exec_constraints(cells, os_constraints, cell_constraints)
    parts = [
        'config_setting(\n    name = "{}_exec",\n    constraint_values = {},\n)\n'.format(cell, repr(constraints[cell]))
        for cell in sorted(cells)
    ]
    aliases = exec_aliases if type(exec_aliases) == "dict" else {target: "//:" + target for target in exec_aliases}

    incompatible = repr({":{}_exec".format(cell): [] for cell in sorted(cells)} | {"//conditions:default": ["@platforms//:incompatible"]})
    parts.extend([
        'alias(\n    name = "{}",\n    actual = select({}),\n{}    visibility = ["//visibility:public"],\n)\n'.format(
            alias,
            repr(
                {":{}_exec".format(cell): "@{}{}".format(repository or cell_repo(name, serving[cell]), aliases[alias]) for cell in sorted(cells)} |
                ({"//conditions:default": alias_defaults[alias]} if alias in alias_defaults else {}),
            ),
            "" if alias in alias_defaults else "    target_compatible_with = select({}),\n".format(incompatible),
        )
        for alias in aliases
    ])
    return "\n".join(parts)

def pins_hub(name, cells, toolchain_type, compatible_with = "exec", exec_aliases = [], os_constraints = {}, repository = None, target_settings = None, cell_constraints = {}):
    """Returns the hub BUILD file of a pin: one toolchain() per cell and the exec_alias_hub of exec_aliases."""
    constraints = _exec_constraints(cells, os_constraints, cell_constraints)
    target_constraints = constraints | {cell: cell_constraints[cell].target_compatible_with for cell in cells if cell in cell_constraints}
    sides = ["exec", "target"] if compatible_with == "both" else [compatible_with]
    parts = [
        toolchain_target(
            name = cell_repo(name, cell),
            toolchain = "@{}//:toolchain".format(repository or cell_repo(name, cell)),
            toolchain_type = toolchain_type,
            target_settings = target_settings,
            visibility = ["//visibility:public"],
            **{
                side + "_compatible_with": (constraints if side == "exec" else target_constraints)[cell]
                for side in sides
            }
        )
        for cell in sorted(cells)
    ]
    if exec_aliases:
        parts.append(exec_alias_hub(name, cells, exec_aliases, os_constraints, repository = repository, cell_constraints = cell_constraints))
    return "\n".join(parts)
