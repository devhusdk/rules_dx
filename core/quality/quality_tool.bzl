"""Names the tool a --@rules_dx//config:tool_<name> flag runs, built for the execution platform."""

load("@dx_lang_settings//:defs.bzl", "SETTINGS_OFF")

visibility("public")

_GO_SETTINGS = {
    str(Label("@rules_go//go/config:" + name)): str(Label("@rules_go//go/private/rules:original_" + name))
    for name in ["linkmode", "msan", "pgoprofile", "pure", "race", "tags"]
}

_GO_PURE_ATTRIBUTE = str(Label("@rules_go//go/private/rules:pure_attribute"))

def _before_go_transition_impl(settings, _attr):
    """Matches non_go_transition of rules_go, whose .bzl file would make every //config user fetch rules_go."""
    restored = {_GO_PURE_ATTRIBUTE: ""}
    for setting, original in _GO_SETTINGS.items():
        restored[setting] = json.decode(settings[original]) if settings[original] else settings[setting]
        restored[original] = ""
    return restored

_before_go_transition = transition(
    implementation = _before_go_transition_impl,
    inputs = _GO_SETTINGS.keys() + _GO_SETTINGS.values(),
    outputs = [_GO_PURE_ATTRIBUTE] + _GO_SETTINGS.keys() + _GO_SETTINGS.values(),
)

DxQualityToolInfo = provider(
    doc = "A quality tool a tool flag names.",
    fields = {
        "binary": "The tool target, configured for the execution platform.",
        "hosted_jars": "The depset of jars the JVM host runs the tool from, or None for a tool that runs in a process of its own.",
    },
)

def _providers(info):
    return [info, platform_common.ToolchainInfo(tool = info)]

def _dx_quality_tool_impl(ctx):
    return _providers(DxQualityToolInfo(binary = ctx.attr.binary, hosted_jars = None))

_ATTRS = {
    "binary": attr.label(allow_files = True, cfg = "exec", mandatory = True, doc = "The tool: an executable target or a single file."),
}

_CFG = None if "go" in SETTINGS_OFF else _before_go_transition

_DEP_GROUP = str(Label("@rules_py//uv/private/constraints/dep_group:dep_group"))
_DEP_GROUP_BASELINE = str(Label("@rules_py//uv/private/constraints/dep_group:baseline"))
_BASELINE_UNSET = "<unset>"

def _before_dep_group_transition_impl(settings, _attr):
    """Matches reset_dep_group_transition of rules_py, whose .bzl file would make every //config user fetch rules_py."""
    baseline = settings[_DEP_GROUP_BASELINE]
    return {
        _DEP_GROUP: settings[_DEP_GROUP] if baseline == _BASELINE_UNSET else baseline,
        _DEP_GROUP_BASELINE: _BASELINE_UNSET,
    }

_before_dep_group_transition = transition(
    implementation = _before_dep_group_transition_impl,
    inputs = [_DEP_GROUP, _DEP_GROUP_BASELINE],
    outputs = [_DEP_GROUP, _DEP_GROUP_BASELINE],
)

_HELPER_CFG = None if "python" in SETTINGS_OFF else _before_dep_group_transition

dx_quality_tool = rule(
    implementation = _dx_quality_tool_impl,
    attrs = _ATTRS,
    cfg = _CFG,
    doc = "Wraps a tool so a --@rules_dx//config:tool_<name> flag can name it.",
)

def _hosted_quality_tool_impl(ctx):
    return _providers(DxQualityToolInfo(binary = ctx.attr.binary, hosted_jars = ctx.attr.jars[DefaultInfo].files))

hosted_quality_tool = rule(
    implementation = _hosted_quality_tool_impl,
    attrs = _ATTRS | {
        "jars": attr.label(cfg = "exec", mandatory = True, doc = "The hosted_jars of the tool."),
    },
    cfg = _CFG,
    doc = "A dx_quality_tool the JVM host can run in its own process.",
)

def _check_helper_impl(ctx):
    return _providers(DxQualityToolInfo(binary = ctx.attr.binary, hosted_jars = None))

check_helper = rule(
    implementation = _check_helper_impl,
    attrs = {
        "binary": attr.label(allow_files = True, mandatory = True, doc = "The target the checks use."),
    },
    cfg = _HELPER_CFG,
    doc = "Wraps a target that checks need beside their tools; it is built in the configuration of the helper_attr that names it, without the dep_group of a Python check.",
)

def helper_attr(name, cfg = "exec", doc = ""):
    """Returns the aspect attribute of the HELPER_DEFAULTS target helper_<name>; read it with helper_target."""
    return attr.label(cfg = cfg, doc = doc, default = Label("//config:helper_" + name))

def helper_target(dep):
    """Returns the target behind a helper_attr."""
    return dep[DxQualityToolInfo].binary

def quality_tool_binary(flag_target, tool):
    """Returns the execution-platform tool target the tool_<tool> flag names; an incompatible wrapper, which has no files, stands for itself."""
    if DxQualityToolInfo not in flag_target and flag_target[DefaultInfo].files.to_list():
        fail("--@rules_dx//config:tool_" + tool + " names " + str(flag_target.label) + ", which is not a dx_quality_tool; wrap it: dx_quality_tool(name = ..., binary = \"" + str(flag_target.label) + "\") from @rules_dx//core:defs.bzl")
    return flag_target[DxQualityToolInfo].binary if DxQualityToolInfo in flag_target else flag_target

def quality_tool_hosted_jars(flag_target):
    """Returns the jars the JVM host runs a flag's tool from, or None for a tool it cannot run."""
    return flag_target[DxQualityToolInfo].hosted_jars if DxQualityToolInfo in flag_target else None

def quality_tool_single_file(flag_target, tool):
    """Returns the one file the tool_<tool> flag's tool produces, or fails naming the flag."""
    binary = quality_tool_binary(flag_target, tool)
    files = binary[DefaultInfo].files.to_list()
    if len(files) != 1:
        fail("--@rules_dx//config:tool_" + tool + ": '" + str(binary.label) + "' must produce a single file")
    return files[0]

def quality_tool_executable(flag_target, tool):
    """Returns the FilesToRunProvider of the tool_<tool> flag's tool, or fails naming the flag."""
    binary = quality_tool_binary(flag_target, tool)
    ftr = binary[DefaultInfo].files_to_run
    if ftr == None or ftr.executable == None:
        fail("--@rules_dx//config:tool_" + tool + ": '" + str(binary.label) + "' must be an executable target")
    return ftr
