"""Renders the tags of the dx module extension and the tools they select for dx_settings."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load(":settings.bzl", "CATALOG", "DEFAULT", "TAGS")
load(":sources.bzl", "CAPABILITIES")

visibility(["//cli/settings"])

_HEADER = """// Generated from core/quality/settings.bzl.

use crate::table::{AttrSpec, FamilyTools, Kind, Overlap, TagSpec};

"""

_KINDS = {
    "choice": "Choice",
    "header": "Header",
    "list": "List",
    "paths": "Paths",
    "percent": "Percent",
    "targets": "Targets",
    "text": "Text",
}

def _slice(ids):
    return "&[" + ", ".join(['"%s"' % id for id in ids]) + "]"

def _kind(row):
    return "Kind::%s%s" % (_KINDS[row.kind], "(%s)" % _slice(row.choices) if row.choices else "")

def _families(name, families):
    out = "pub(crate) const %s: &[FamilyTools] = &[\n" % name
    for family, entry in sorted(families.items()):
        out += "    FamilyTools {\n        id: \"%s\",\n" % family
        for capability in CAPABILITIES:
            out += "        %s: %s,\n" % (capability, _slice(entry.get(capability, [])))
        out += "    },\n"
    return out + "];\n\n"

def _tags():
    out = "pub(crate) const TAGS: &[TagSpec] = &[\n"
    for name, tag in sorted(TAGS.items()):
        out += "    TagSpec {\n        name: \"%s\",\n        doc: %s,\n        attrs: &[\n" % (name, json.encode(tag.doc))
        for key, row in sorted(tag.attrs.items()):
            out += "            AttrSpec { name: \"%s\", kind: %s, required: %s, wanted: \"%s\", doc: %s },\n" % (key, _kind(row), "true" if row.required else "false", row.wanted, json.encode(row.doc))
        out += "        ],\n    },\n"
    return out + "];\n\n"

def settings_rust():
    """Returns the full text of the generated settings table."""
    out = _HEADER + _tags()
    out += "pub(crate) const DEFAULT: &[&str] = %s;\n\n" % _slice(DEFAULT)
    out += _families("DEFAULTS", CATALOG.defaults) + _families("SUPPORTED", CATALOG.supported)
    out += "pub(crate) const TOOLS: &[&str] = %s;\n\n" % _slice(CATALOG.tools)
    out += "pub(crate) const OVERLAPS: &[Overlap] = &[\n"
    for family, class_id, concern, first, second in CATALOG.overlaps:
        out += '    Overlap {\n        family: "%s",\n        class: "%s",\n        concern: "%s",\n        tools: [("%s", "%s"), ("%s", "%s")],\n    },\n' % (family, class_id, concern, first[0], first[1], second[0], second[1])
    return out + "];\n"

def settings_gen(name, out):
    """Declares the generated settings table as a build output."""
    write_file(
        name = name,
        out = out,
        content = settings_rust().splitlines() + [""],
    )
