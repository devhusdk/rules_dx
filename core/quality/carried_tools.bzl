"""Quality tools that a target carries, so only a workspace that has such targets analyzes them."""

load("//core/quality:pipeline.bzl", "aspect_capability_blocked")
load("//core/quality:sources.bzl", "OWN_REPO", "QualityToolsInfo")
load("//core/quality:unavailable_tool.bzl", "DxUnavailableToolInfo")

visibility(["//core", "//julia/private/quality", "//perl/private/quality", "//swift/private/quality"])

def carried_tool_attrs(quality_tools):
    """Returns the private attributes that hold the executables of a dict of tool ID to label."""
    attrs = {}
    for tool_id, label in (quality_tools or {}).items():
        attrs["_dx_tool_" + tool_id] = attr.label(default = label, cfg = "exec", executable = True)
    return attrs

def carried_tool_providers(ctx, quality_tools):
    """Returns the QualityToolsInfo of the tools in the attributes of carried_tool_attrs, in a list that is empty without tools."""
    if not quality_tools:
        return []
    tools = {}
    files = {}
    runfiles = {}
    unavailable = []
    for tool_id in quality_tools:
        tool = getattr(ctx.attr, "_dx_tool_" + tool_id)
        tools[tool_id] = tool[DefaultInfo].files_to_run
        files[tool_id] = tool[DefaultInfo].files
        runfiles[tool_id] = tool[DefaultInfo].default_runfiles.files
        if DxUnavailableToolInfo in tool:
            unavailable.append(tool_id)
    return [QualityToolsInfo(tools = tools, files = files, runfiles = runfiles, unavailable = unavailable)]

def plain_tools_aspect(kinds, quality_tools):
    """Builds the aspect that gives the plain upstream targets of the named rule kinds the tools that the dx rules carry."""

    def _admits(ctx):
        kind = ctx.rule.qualified_kind
        if kind.rule_name not in kinds or kind.file_label == None or kind.file_label.repo_name == OWN_REPO:
            return False
        return ctx.rule.label.repo_name == "" and not ctx.rule.label.name.endswith("_upstream")

    def _impl(_target, ctx):
        return carried_tool_providers(ctx, quality_tools)

    return aspect(
        implementation = _impl,
        doc = "Gives a plain upstream target the quality tools that the dx rule of its language carries.",
        attrs = carried_tool_attrs(quality_tools),
        propagation_predicate = _admits,
    )

SchemaToolsInfo = provider(
    doc = "The tools that check a target's `schemas` where the workspace turns them off.",
    fields = {"tools": "tool ID to the target of its shipped tool"},
)

SCHEMAS_TAG = "dx-schemas"

def _names_schemas(ctx):
    if ctx.rule.label.repo_name != "":
        return False
    tags = ctx.rule.attr.tags.value
    return SCHEMAS_TAG in tags and not aspect_capability_blocked(struct(tags = tags), "typecheck")

def _schema_tools_impl(_target, ctx):
    return [SchemaToolsInfo(tools = {"taplo": ctx.attr._shipped_taplo})]

schema_tools_aspect = aspect(
    implementation = _schema_tools_impl,
    doc = "Gives a target with `schemas` its checker, so only a check of such a target fetches it, and a build does not.",
    attrs = {"_shipped_taplo": attr.label(default = "//config:tool_taplo_default")},
    propagation_predicate = _names_schemas,
    provides = [SchemaToolsInfo],
)
