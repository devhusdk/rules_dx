"""Writes the versions dx init scaffolds as a Rust source file."""

load("@dx_pins_data//:dx_playwright.bzl", "DATA")
load(
    ":versions.bzl",
    "TYPESCRIPT_VERSION",
)

visibility("private")

_CONSTS = [
    ("TYPESCRIPT_INTEGRITY", DATA["typescript"]["integrity"]),
    ("TYPESCRIPT_VERSION", TYPESCRIPT_VERSION),
]

def _versions_rs_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".rs")
    lines = []
    for name, value in _CONSTS:
        lines.append("pub const {}: &str = {};".format(name, json.encode(value)))
    ctx.actions.write(out, "\n".join(lines) + "\n")
    return [DefaultInfo(files = depset([out]))]

versions_rs = rule(
    implementation = _versions_rs_impl,
    doc = "Writes version pins as Rust constants.",
)
