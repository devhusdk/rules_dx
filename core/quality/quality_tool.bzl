"""Names the tool a --@rules_dx//config:tool_<name> flag runs, built for the execution platform."""

load("@dx_lang_settings//:defs.bzl", "SETTINGS_OFF")
load("@dx_lang_settings//:scala.bzl", "SCALA_VERSION")

visibility("public")

_GO_SETTINGS = {
    str(Label("@rules_go//go/config:" + name)): str(Label("@rules_go//go/private/rules:original_" + name))
    for name in ["linkmode", "msan", "pgoprofile", "pure", "race", "tags"]
}

_GO_PURE_ATTRIBUTE = str(Label("@rules_go//go/private/rules:pure_attribute"))

def _before_go(settings):
    """Matches non_go_transition of rules_go, whose .bzl file would make every //config user fetch rules_go."""
    restored = {_GO_PURE_ATTRIBUTE: ""}
    for setting, original in _GO_SETTINGS.items():
        restored[setting] = json.decode(settings[original]) if settings[original] else settings[setting]
        restored[original] = ""
    return restored

_DEP_GROUP = str(Label("@rules_py//uv/private/constraints/dep_group:dep_group"))
_DEP_GROUP_BASELINE = str(Label("@rules_py//uv/private/constraints/dep_group:baseline"))
_BASELINE_UNSET = "<unset>"

def _before_dep_group(settings):
    """Matches reset_dep_group_transition of rules_py, whose .bzl file would make every //config user fetch rules_py."""
    baseline = settings[_DEP_GROUP_BASELINE]
    return {
        _DEP_GROUP: settings[_DEP_GROUP] if baseline == _BASELINE_UNSET else baseline,
        _DEP_GROUP_BASELINE: _BASELINE_UNSET,
    }

_SCALA_SETTING = str(Label("@rules_scala_config//:scala_version"))

def _default_scala(_settings):
    return {_SCALA_SETTING: SCALA_VERSION}

_RESETS = {
    "go": struct(
        reset = _before_go,
        inputs = _GO_SETTINGS.keys() + _GO_SETTINGS.values(),
        outputs = [_GO_PURE_ATTRIBUTE] + _GO_SETTINGS.keys() + _GO_SETTINGS.values(),
    ),
    "python": struct(
        reset = _before_dep_group,
        inputs = [_DEP_GROUP, _DEP_GROUP_BASELINE],
        outputs = [_DEP_GROUP, _DEP_GROUP_BASELINE],
    ),
    "scala": struct(reset = _default_scala, inputs = [], outputs = [_SCALA_SETTING]),
}

def _shared_cfg(langs):
    """Returns the rule transition that undoes the settings the targets of langs carry, or None in a repo without them."""
    resets = [_RESETS[lang] for lang in langs if lang not in SETTINGS_OFF]
    if not resets:
        return None

    def _impl(settings, _attr):
        shared = {}
        for lang in resets:
            shared.update(lang.reset(settings))
        return shared

    return transition(
        implementation = _impl,
        inputs = [setting for lang in resets for setting in lang.inputs],
        outputs = [setting for lang in resets for setting in lang.outputs],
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

def _dx_quality_tool_rule(langs, doc):
    return rule(implementation = _dx_quality_tool_impl, attrs = _ATTRS, cfg = _shared_cfg(langs), doc = doc)

dx_quality_tool = _dx_quality_tool_rule(
    ["go", "python"],
    "Wraps a tool so a --@rules_dx//config:tool_<name> flag can name it.",
)

shared_quality_tool = _dx_quality_tool_rule(
    ["go", "python", "scala"],
    "A dx_quality_tool whose binary is the same for every Scala version, so all of them share one build of it.",
)

def _hosted_quality_tool_impl(ctx):
    return _providers(DxQualityToolInfo(binary = ctx.attr.binary, hosted_jars = ctx.attr.jars[DefaultInfo].files))

def _hosted_quality_tool_rule(langs, doc):
    return rule(
        implementation = _hosted_quality_tool_impl,
        attrs = _ATTRS | {
            "jars": attr.label(cfg = "exec", mandatory = True, doc = "The hosted_jars of the tool."),
        },
        cfg = _shared_cfg(langs),
        doc = doc,
    )

hosted_quality_tool = _hosted_quality_tool_rule(
    ["go", "python", "scala"],
    "A shared_quality_tool the JVM host can run in its own process.",
)

scala_hosted_quality_tool = _hosted_quality_tool_rule(
    ["go", "python"],
    "A hosted_quality_tool built for the Scala version of the target it checks.",
)

def _check_helper_impl(ctx):
    return _providers(DxQualityToolInfo(binary = ctx.attr.binary, hosted_jars = None))

def _check_helper_rule(langs, doc):
    return rule(
        implementation = _check_helper_impl,
        attrs = {
            "binary": attr.label(allow_files = True, mandatory = True, doc = "The target the checks use."),
        },
        cfg = _shared_cfg(langs),
        doc = doc,
    )

check_helper = _check_helper_rule(
    ["python", "scala"],
    "Wraps a target that checks need beside their tools; it is built in the configuration of the helper_attr that names it, without the dep_group of a Python check or the Scala version of a Scala one.",
)

scala_check_helper = _check_helper_rule(
    ["python"],
    "A check_helper built for the Scala version of the target it checks.",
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
