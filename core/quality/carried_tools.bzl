"""Quality tools that the check aspects give the targets of a language, so only a check of such a target resolves them."""

load("//config:tool_defaults.bzl", "carried_tool")
load("//core/quality:quality_tool.bzl", "DxQualityToolInfo", "helper_attr")
load("//core/quality:sources.bzl", "OWN_REPO", "QualityToolsInfo")
load("//core/quality:unavailable_tool.bzl", "DxUnavailableToolInfo")

visibility(["//core/quality", "//dart/private/quality", "//julia/private/quality", "//perl/private/quality", "//swift/private/quality", "//zig/private/quality"])

def _tool_attrs(quality_tools, helpers):
    attrs = {"_dx_tool_" + helper: helper_attr(helper) for helper in helpers}
    for tool_id in quality_tools:
        attrs["_dx_tool_" + tool_id] = attr.label(default = carried_tool(tool_id))
    return attrs

def _tools_info(ctx, quality_tools):
    tools = {}
    files = {}
    runfiles = {}
    unavailable = []
    for tool_id in quality_tools:
        tool = getattr(ctx.attr, "_dx_tool_" + tool_id)[DxQualityToolInfo].binary
        tools[tool_id] = tool[DefaultInfo].files_to_run
        files[tool_id] = tool[DefaultInfo].files
        runfiles[tool_id] = tool[DefaultInfo].default_runfiles.files
        if DxUnavailableToolInfo in tool:
            unavailable.append(tool_id)
    return QualityToolsInfo(tools = tools, files = files, runfiles = runfiles, unavailable = unavailable)

def carried_tools_aspect(rule_files, table, plain_kinds = [], helpers = []):
    """Builds the aspect that gives the tools with a target_tool in a real tool table to the targets of the dx rules in rule_files, and to the plain upstream targets of the kinds in plain_kinds; helpers names the check helpers that come with them."""
    files = {file: True for file in rule_files}
    quality_tools = [tool for tool, spec in table.items() if "target_tool" in spec]

    def _admits(ctx):
        kind = ctx.rule.qualified_kind
        if ctx.rule.label.repo_name != "" or kind.file_label == None:
            return False
        if kind.file_label in files:
            return True
        return kind.rule_name in plain_kinds and kind.file_label.repo_name != OWN_REPO and not ctx.rule.label.name.endswith("_upstream")

    def _impl(_target, ctx):
        return [_tools_info(ctx, quality_tools + helpers)]

    return aspect(
        implementation = _impl,
        doc = "Gives a target the quality tools of its language.",
        attrs = _tool_attrs(quality_tools, helpers),
        propagation_predicate = _admits,
    )
