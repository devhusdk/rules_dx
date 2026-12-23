"""Renders the curated tool selection that dx_config reads from curated_defaults.bzl."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load(":adapters.bzl", "REAL_ADAPTERS", "REAL_CLASS_TO_FAMILY", "family_tools")
load(":curated_defaults.bzl", "CROSS_FAMILY_TOOLS", "CURATED_DEFAULTS")
load(":overlaps.bzl", "overlap_rows")
load(":sources.bzl", "CAPABILITIES")
load(":tools.bzl", "TOOLS")

visibility(["//cli/..."])

_HEADER = """// Generated from core/quality/curated_defaults.bzl and core/quality/tools.bzl.

use crate::select::{FamilyTools, Overlap};

"""

def _slice(ids):
    return "&[" + ", ".join(['"%s"' % id for id in ids]) + "]"

def _families(name, families):
    out = "pub(crate) const %s: &[FamilyTools] = &[\n" % name
    for family, entry in sorted(families.items()):
        out += "    FamilyTools {\n        id: \"%s\",\n" % family
        for capability in CAPABILITIES:
            out += "        %s: %s,\n" % (capability, _slice(entry[capability]))
        out += "    },\n"
    return out + "];\n\n"

def curated_rust():
    """Returns the full text of the generated selection table."""
    supported = {
        family: entry
        for family, entry in family_tools(REAL_ADAPTERS, REAL_CLASS_TO_FAMILY).items()
        if any(entry.values())
    }
    out = _HEADER + _families("FAMILIES", CURATED_DEFAULTS) + _families("SUPPORTED", supported)
    out += "pub(crate) const OPT_IN_FAMILIES: &[&str] = &[\n"
    out += "".join(['    "%s",\n' % id for id in sorted(supported.keys()) if id not in CURATED_DEFAULTS])
    out += "];\n\npub const CROSS_FAMILY_TOOLS: &[&str] = &[\n"
    out += "".join(['    "%s",\n' % id for id in sorted(CROSS_FAMILY_TOOLS)])
    out += "];\n\npub(crate) const TOOLS: &[&str] = &[\n"
    out += "".join(['    "%s",\n' % id for id in sorted([tool.id for tool in TOOLS])])
    out += "];\n\npub(crate) const OVERLAPS: &[Overlap] = &[\n"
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
