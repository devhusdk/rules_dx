"""The defaults of the per-tool config label_flags of the workspace being built."""

load("@dx_workspace//:defs.bzl", "CONFIG_TOOLS")
load(":config_flags.bzl", "CONFIG_FLAG_DEFAULTS")

visibility("private")

def config_flag_default(name):
    """The config the flag name defaults to: the workspace's own root config of the tool, else the CONFIG_FLAG_DEFAULTS one."""
    tool = name.removeprefix("config_")
    if tool in CONFIG_TOOLS:
        return Label("@dx_workspace//:" + tool)
    return Label(CONFIG_FLAG_DEFAULTS[name])
