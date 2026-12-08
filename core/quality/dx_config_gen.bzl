"""Renders the curated tool selection that dx_config reads from curated_defaults.bzl."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("//core/quality/private:native_config_impl.bzl", "CONFIG_TOOL_ALIASES")
load(":adapters.bzl", "REAL_CLASS_TO_FAMILY")
load(":curated_defaults.bzl", "CROSS_FAMILY_TOOLS", "CURATED_DEFAULTS")
load(":overlaps.bzl", "overlap_rows")
load(":tools.bzl", "TOOLS")

visibility(["//cli/..."])

_HEADER = """// Generated from core/quality/curated_defaults.bzl and core/quality/tools.bzl.

use crate::select::{CuratedFamily, Overlap};

"""

def _slice(ids):
    return "&[" + ", ".join(['"%s"' % id for id in ids]) + "]"

def _opt_in_families():
    families = {}
    for tool in TOOLS:
        for classes in tool.adapters.values():
            for class_id in classes:
                family = REAL_CLASS_TO_FAMILY[class_id]
                if family not in CURATED_DEFAULTS:
                    families[family] = True
    return sorted(families.keys())

def curated_rust():
    """Returns the full text of the generated selection table."""
    out = _HEADER + "pub const FAMILIES: &[CuratedFamily] = &[\n"
    for family in sorted(CURATED_DEFAULTS.keys()):
        entry = CURATED_DEFAULTS[family]
        out += "    CuratedFamily {\n        id: \"%s\",\n" % family
        for capability in ["lint", "format", "typecheck", "audit"]:
            out += "        %s: %s,\n" % (capability, _slice(entry[capability]))
        out += "    },\n"
    out += "];\n\npub const OPT_IN_FAMILIES: &[&str] = &[\n"
    out += "".join(['    "%s",\n' % id for id in _opt_in_families()])
    out += "];\n\n/// Ids of the tools that serve more than one family.\npub const CROSS_FAMILY_TOOLS: &[&str] = &[\n"
    out += "".join(['    "%s",\n' % id for id in sorted(CROSS_FAMILY_TOOLS)])
    out += "];\n\n/// Tools that read the config of another tool, with that tool.\npub const CONFIG_TOOL_ALIASES: &[(&str, &str)] = &[\n"
    out += "".join(['    ("%s", "%s"),\n' % (tool, CONFIG_TOOL_ALIASES[tool]) for tool in sorted(CONFIG_TOOL_ALIASES.keys())])
    out += "];\n\n/// Ids of every tool.\npub const TOOLS: &[&str] = &[\n"
    out += "".join(['    "%s",\n' % id for id in sorted([tool.id for tool in TOOLS])])
    out += "];\n\npub const OVERLAPS: &[Overlap] = &[\n"
    for family, class_id, concern, first, second in overlap_rows():
        out += '    Overlap {\n        family: "%s",\n        class: "%s",\n        concern: "%s",\n        tools: [("%s", "%s"), ("%s", "%s")],\n    },\n' % (family, class_id, concern, first[0], first[1], second[0], second[1])
    return out + "];\n"

def dx_config_gen(name, out):
    """Declares the generated selection table as a build output."""
    write_file(
        name = name,
        out = out,
        content = curated_rust().splitlines() + [""],
    )
