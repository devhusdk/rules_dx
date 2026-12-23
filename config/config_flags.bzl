"""Default label of each per-tool config label_flag in //config: the config rules_dx ships, else //config:no_config."""

load("//core/quality/private:native_config_impl.bzl", "base_dirs", "config_tool_ids")

visibility(["//core/quality", "//core/testing"])

CONFIG_FLAG_DEFAULTS = {
    "config_" + tool: "//core/quality/configs/%s:config" % base_dirs()[tool] if tool in base_dirs() else "//config:no_config"
    for tool in config_tool_ids()
}
