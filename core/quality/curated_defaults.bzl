"""The quality tools that run by default: every tool, except where its support row says why it is off."""

load("@dx_langs//:langs.bzl", "CORE_FAMILIES")
load(":adapters.bzl", "REAL_CLASS_TO_FAMILY", "family_tools")
load(":tools.bzl", "TOOLS")

visibility(["//config/...", "//core/quality/..."])

NO_LINTER = {
    family: row["no_linter"]
    for family, row in CORE_FAMILIES.items()
    if "no_linter" in row
}

def off_rows(tools = TOOLS):
    """Returns the support rows of the tools that do not run by default, in the order of the tools."""
    return [
        record
        for tool in tools
        for record in tool.support
        if "collides_with" in record or "off" in record
    ]

def default_tools(tools = TOOLS, class_to_family = REAL_CLASS_TO_FAMILY):
    """Maps each family that has a tool to its default tools, per capability."""
    off = {
        (record["tool"], record["capability"], class_id): True
        for record in off_rows(tools)
        for class_id in record["classes"]
    }
    adapters = {
        tool.id: {
            capability: [class_id for class_id in classes if (tool.id, capability, class_id) not in off]
            for capability, classes in tool.adapters.items()
        }
        for tool in tools
    }
    families = family_tools(adapters, class_to_family)
    return {family: families[family] for family in sorted(families) if any(families[family].values())}

CURATED_DEFAULTS = default_tools()
