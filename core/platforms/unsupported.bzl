"""The languages the dx CLI names when it skips their targets, and the JSON it reads."""

load("//core/modules:langs.bzl", "LANGS")
load("//core/modules:platforms.bzl", "SUPPORTED_PLATFORMS")

UNSUPPORTED_CONSTRAINTS = {
    name: "//core/platforms:" + name + "_unsupported"
    for name in ["android", "flutter", "fortran", "haskell", "julia", "msix", "ocaml", "php"]
}

def _unsupported_json_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".json")
    languages = {}
    for name, label in UNSUPPORTED_CONSTRAINTS.items():
        reasons = LANGS[name].get("unsupported", {})
        languages[label] = {
            "platforms": {platform: reasons[platform] for platform in SUPPORTED_PLATFORMS if platform in reasons},
            "title": LANGS[name]["title"],
        }
    ctx.actions.write(out, json.encode_indent(languages, indent = "  ") + "\n")
    return [DefaultInfo(files = depset([out]))]

unsupported_json = rule(
    implementation = _unsupported_json_impl,
    doc = "Writes the unsupported platforms and reason of each language in UNSUPPORTED_CONSTRAINTS.",
)
