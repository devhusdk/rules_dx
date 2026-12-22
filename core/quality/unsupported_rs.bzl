"""Writes the platforms each language runs on, and why not on the others, as a Rust source file."""

load("//core/modules:langs.bzl", "LANGS", "NON_LANGUAGES")

visibility("private")

def _language(name, manifest):
    reasons = [
        "({}, {})".format(json.encode(platform), json.encode(reason))
        for platform, reason in manifest.get("unsupported", {}).items()
    ]
    return "Language {{ name: {}, platforms: &{}, reasons: &[{}], title: {} }}".format(
        json.encode(name),
        json.encode(manifest["platforms"]),
        ", ".join(reasons),
        json.encode(manifest["title"]),
    )

def _unsupported_rs_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".rs")
    languages = [_language(name, manifest) for name, manifest in (LANGS | NON_LANGUAGES).items()]
    ctx.actions.write(out, "\n".join([
        "pub const LANGUAGES: &[Language] = &[{}];".format(", ".join(languages)),
        "",
        "#[derive(Clone, Copy, Debug)]",
        "pub struct Language {",
        "    pub name: &'static str,",
        "    pub platforms: &'static [&'static str],",
        "    pub reasons: &'static [(&'static str, &'static str)],",
        "    pub title: &'static str,",
        "}",
        "",
    ]))
    return [DefaultInfo(files = depset([out]))]

unsupported_rs = rule(
    implementation = _unsupported_rs_impl,
    doc = "Writes the platforms and the unsupported platforms of each lang.json as Rust constants.",
)
