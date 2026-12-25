"""Targets without the attributes that Gazelle leaves out, and the values the macros give them."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")

visibility("private")

def _declared(target):
    """Returns what the macro of target declared, without the name of target."""
    return {
        name.replace(target, ""): repr(sorted(declared.items())).replace(target, "")
        for name, declared in native.existing_rules().items()
        if target in name
    }

def _named(given, target):
    """Returns the attributes for target, whose files no other target may compile too."""
    return {
        attr: [src.replace("{name}", target) for src in value] if attr == "srcs" else value
        for attr, value in given.items()
    }

def default_attrs(name, out, attrs, rules, written = {}, visibility = None):
    """Declares each (kind, macro, attributes) of rules without attrs[kind], or attrs["test"] for the other kinds, and writes the values it then has to out. "{name}" in srcs is the name of the target.

    A macro uses the attributes in written[kind] up, so their defaults are no attribute of a target. Out gets the value given here when the macro declares the same targets with and without it, else null.
    """
    defaults = {}
    for kind, macro, given in rules:
        target = "default_" + kind
        macro(name = target, tags = ["manual"], **_named(given, target))
        declared = native.existing_rule(target)
        defaults[kind] = {attr: declared[attr] for attr in attrs.get(kind, attrs["test"])}
        for attr, value in written.get(kind, {}).items():
            with_attr = "written_" + attr + "_" + kind
            macro(name = with_attr, tags = ["manual"], **(_named(given, with_attr) | {attr: value}))
            defaults[kind][attr] = value if _declared(with_attr) == _declared(target) else None
    write_file(
        name = name,
        out = out,
        content = [json.encode_indent(defaults), ""],
        visibility = visibility,
    )
