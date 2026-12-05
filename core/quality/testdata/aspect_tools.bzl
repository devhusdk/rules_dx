"""Writes the tools and toolchain types each shard aspect wires as JSON."""

load(":all_languages.bzl", "real_aspect_tools")

visibility("private")

def _aspect_tools_json_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".json")
    ctx.actions.write(out, json.encode_indent(real_aspect_tools()) + "\n")
    return [DefaultInfo(files = depset([out]))]

aspect_tools_json = rule(
    implementation = _aspect_tools_json_impl,
    doc = "Writes {\"<file>%<aspect>\": {\"tools\": [...], \"toolchains\": [...]}} for every shard aspect.",
)
