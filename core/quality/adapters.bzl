"""Which classes each quality tool handles, and which families have no tool."""

load(":sources.bzl", "CAPABILITIES")
load(":taxonomy.bzl", "CLASS_TO_FAMILY")
load(":tool_defs.bzl", "is_canonical_token")
load(":tools.bzl", "TOOLS")

visibility(["//core/...", "//tools/..."])

REAL_ADAPTERS = {tool.id: tool.adapters for tool in TOOLS}

REAL_CLASS_TO_FAMILY = CLASS_TO_FAMILY

def check_only_classes(tools):
    """Maps each tool that fixes only some classes of a capability to the classes it only checks, per capability."""
    found = {}
    for tool in tools:
        for capability in tool.adapters:
            by_fix = {}
            for record in tool.support:
                if record["capability"] == capability:
                    by_fix.setdefault(record["fix"], []).extend(record["classes"])
            if len(by_fix) > 1:
                found.setdefault(tool.id, {})[capability] = by_fix["check_only"]
    return found

CHECK_ONLY_CLASSES = check_only_classes(TOOLS)

UNSAFE_FIX_TOOLS = [tool.id for tool in TOOLS if tool.unsafe_fixes]

def family_tools(adapters, class_to_family):
    """Maps each family to the sorted tools with an adapter for one of its classes, per capability."""
    families = {
        family: {capability: {} for capability in CAPABILITIES}
        for family in class_to_family.values()
    }
    for tool_id, capabilities in adapters.items():
        for capability, classes in capabilities.items():
            for class_id in classes:
                families[class_to_family[class_id]][capability][tool_id] = True
    return {
        family: {capability: sorted(tools.keys()) for capability, tools in capabilities.items()}
        for family, capabilities in families.items()
    }

def uncovered_tools(capability, families, runs):
    """Lists each tool and class of the families that a policy can select for the capability but that runs, a map from tool to classes, lacks."""
    return [
        ":".join([capability, tool, class_id])
        for tool, capabilities in REAL_ADAPTERS.items()
        for class_id in capabilities.get(capability, [])
        if REAL_CLASS_TO_FAMILY[class_id] in families and class_id not in runs.get(tool, {})
    ]

NOT_APPLICABLE = {
    "lint": {
        "cue": "cue vet is the only CUE analysis and it is already the typecheck capability; the pinned cue binary has no separate linter",
    },
    "format": {
        "asciidoc": "markup; no maintained AsciiDoc formatter exists, asciidoctor only lints and converts",
        "capnp": "schema IDL; no maintained .capnp formatter exists, capnp only validates",
        "flatbuffers": "schema IDL; no maintained .fbs formatter exists, flatc only validates",
        "oci_image": "image config; an image is a tar of layers, not text",
        "thrift": "schema IDL; the thrift compiler has no formatter, it only validates",
    },
    "typecheck": {
        "bicep": "declarative templates; bicep lint already reports compile errors and analyzer rules, so there is no separate type check",
        "dockerfile": "no static type system; hadolint covers lint",
        "gherkin": "natural-language scenarios; no type system",
        "html_template": "markup templates; no static type system",
        "jsonnet": "dynamically typed; no maintained type checker (the official linter only flags unused variables)",
        "latex": "typesetting macro language; no static type system",
        "make": "no static type system; build language with untyped strings",
        "markdown": "markup; no static type system",
        "nix": "dynamically typed expression language; no maintained type checker",
        "starlark": "dynamically typed; no maintained standalone type checker, buildifier covers lint",
        "cmake": "no static type system; build language with untyped strings",
        "css": "no static type system; stylelint covers lint",
        "perl": "dynamically typed; no maintained type checker",
        "powershell": "no type checker; PSScriptAnalyzer is a linter only",
        "rst": "markup; no static type system",
        "shell": "no static type system; shellcheck covers lint",
        "asciidoc": "markup; no static type system",
        "sql": "type checking needs a database schema and dialect; standalone .sql files carry neither",
        "typst": "dynamically typed markup; no standalone type checker",
        "xml": "data format; schema validation is not type checking",
    },
}

def not_applicable_error(not_applicable, adapters, class_to_family):
    """Validates a not-applicable declaration against the adapter registry."""
    families = {}
    for family in class_to_family.values():
        families[family] = True
    for capability in not_applicable:
        if capability not in ["lint", "format", "typecheck"]:
            return "not applicable: unknown capability '" + str(capability) + "'"
        for family, reason in not_applicable[capability].items():
            if family not in families:
                return "not applicable: unknown family '" + str(family) + "' for " + capability
            if reason == "":
                return "not applicable: empty reason for " + capability + ":" + family
            for tool_id in adapters:
                for class_id in adapters[tool_id].get(capability, []):
                    if class_to_family.get(class_id) == family:
                        return "not applicable: " + capability + ":" + family + " contradicts tool '" + tool_id + "'"
    return ""

def adapter_registry_schema_error():
    """Validates the adapter-registry schema."""
    for class_id in REAL_CLASS_TO_FAMILY:
        if not is_canonical_token(class_id):
            return "adapter registry: non-canonical class '" + str(class_id) + "'"
        family = REAL_CLASS_TO_FAMILY[class_id]
        if not is_canonical_token(family):
            return "adapter registry: non-canonical family '" + str(family) + "' for class '" + class_id + "'"
    for tool_id in REAL_ADAPTERS:
        if not is_canonical_token(tool_id):
            return "adapter registry: non-canonical tool '" + str(tool_id) + "'"
        for capability in REAL_ADAPTERS[tool_id]:
            if capability not in ["format", "lint", "typecheck"]:
                return "adapter registry: unknown capability '" + capability + "' for tool '" + tool_id + "'"
            for class_id in REAL_ADAPTERS[tool_id][capability]:
                if not is_canonical_token(class_id):
                    return "adapter registry: non-canonical class '" + str(class_id) + "' for tool '" + tool_id + "'"
                if class_id not in REAL_CLASS_TO_FAMILY:
                    return "adapter registry: tool '" + tool_id + "' names unclassified class '" + class_id + "'"
    return not_applicable_error(NOT_APPLICABLE, REAL_ADAPTERS, REAL_CLASS_TO_FAMILY)
