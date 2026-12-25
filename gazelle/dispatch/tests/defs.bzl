"""Targets without the attributes that Gazelle leaves out, and the values the macros give them."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")

visibility("private")

def default_attrs(name, out, attrs, rules, visibility = None):
    """Declares each (kind, macro, attributes) of rules without attrs[kind], or attrs["test"] for the other kinds, and writes the values it then has to out."""
    defaults = {}
    for kind, macro, given in rules:
        target = "default_" + kind
        macro(name = target, tags = ["manual"], **given)
        declared = native.existing_rule(target)
        defaults[kind] = {attr: declared[attr] for attr in attrs.get(kind, attrs["test"])}
    write_file(
        name = name,
        out = out,
        content = [json.encode_indent(defaults), ""],
        visibility = visibility,
    )
