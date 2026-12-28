"""The license, security and update targets of one dependency set."""

load("//cli/launcher:defs.bzl", "dx_subcommand")

visibility("public")

_SUBCOMMANDS = ["license", "security", "update"]

def dx_dependency_set(name, tags = [], **kwargs):
    """Declares `<name>.license`, `<name>.security` and `<name>.update`, which run that dx command on the dependency set `name`."""
    for subcommand in _SUBCOMMANDS:
        dx_subcommand(
            name = name + "." + subcommand,
            dx = Label("@dx_prebuilt//:dx"),
            subcommand = subcommand,
            subcommand_args = [name],
            tags = tags + ["manual"],
            **kwargs,
        )
