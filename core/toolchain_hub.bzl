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

def pins_hub(name, cells, toolchain_type, compatible_with = "exec", os_constraints = {}, repository = None, target_settings = None, cell_constraints = {}):
    """Returns the hub BUILD file of a pin: one toolchain() per cell."""
    constraints = _exec_constraints(cells, os_constraints, cell_constraints)
    target_constraints = constraints | {cell: cell_constraints[cell].target_compatible_with for cell in cells if cell in cell_constraints}
    sides = ["exec", "target"] if compatible_with == "both" else [compatible_with]
    return "\n".join([
        toolchain_target(
            name = cell_repo(name, cell),
            toolchain = "@{}//:toolchain".format(repository or cell_repo(name, cell)),
            toolchain_type = toolchain_type,
            target_settings = target_settings,
            visibility = ["//visibility:public"],
            **{
                side + "_compatible_with": (constraints if side == "exec" else target_constraints)[cell]
                for side in sides
            },
        )
        for cell in sorted(cells)
    ])
