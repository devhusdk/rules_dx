"""The hub BUILD file text of a tool with a repository per exec platform; kept apart from //core:toolchain_hub.bzl, which cached repository rules load."""

load(":cell_archive.bzl", "cell_repo")
load(":cells.bzl", "compat_cases")
load(":platform_table.bzl", "platform_constraints")

visibility("//...")

def exec_alias_hub(name, cells, exec_aliases, lang, alias_defaults = {}, served_by = {}):
    """Returns an alias per exec_aliases target selecting the exec platform cell; elsewhere one without an alias_defaults entry is incompatible for the language's reason."""
    serving = {cell: cell for cell in cells} | served_by
    cells = serving.keys()
    parts = [
        'config_setting(\n    name = "{}_exec",\n    constraint_values = {},\n)\n'.format(cell, repr(platform_constraints(cell)))
        for cell in sorted(cells)
    ]
    aliases = exec_aliases if type(exec_aliases) == "dict" else {target: "//:" + target for target in exec_aliases}

    incompatible = repr(compat_cases([":{}_exec".format(cell) for cell in sorted(cells)], lang))
    parts.extend([
        'alias(\n    name = "{}",\n    actual = select({}),\n{}    visibility = ["//visibility:public"],\n)\n'.format(
            alias,
            repr(
                {":{}_exec".format(cell): "@{}{}".format(cell_repo(name, serving[cell]), aliases[alias]) for cell in sorted(cells)} |
                ({"//conditions:default": alias_defaults[alias]} if alias in alias_defaults else {}),
            ),
            "" if alias in alias_defaults else "    target_compatible_with = select({}),\n".format(incompatible),
        )
        for alias in aliases
    ])
    return "\n".join(parts)
