"""Writes the platforms each language, limited rule and tool runs on, and why not on the others, as a Rust source file."""

load("//core/modules:langs.bzl", "LANGS", "NON_LANGUAGES")
load("//core/modules:platforms.bzl", "SUPPORTED_PLATFORMS")
load("//core/platforms:limits.bzl", "LIMITS")
load("//core/quality/artifacts:hub.bzl", "UNSUPPORTED_TOOLS")
load(":support.bzl", "SUPPORT_RECORDS", "tool_platforms")

visibility("private")

def _reasons(reasons):
    return "&[{}]".format(", ".join([
        "({}, {})".format(json.encode(platform), json.encode(reason))
        for platform, reason in reasons.items()
    ]))

def _subject(name, platforms, reasons, title):
    return "Subject {{ name: {}, platforms: &{}, reasons: {}, title: {} }}".format(
        json.encode(name),
        json.encode(platforms),
        _reasons(reasons),
        json.encode(title),
    )

def _hub_tools():
    reasons = {}
    for platform, tools in UNSUPPORTED_TOOLS.items():
        for tool, reason in tools.items():
            reasons.setdefault(tool, {})[platform] = reason
    return [_subject("tool_" + tool, tool_platforms(tool), why, tool) for tool, why in reasons.items()]

def _limits():
    return [
        _subject(
            name,
            limit["platforms"],
            {platform: limit["reason"] for platform in SUPPORTED_PLATFORMS if platform not in limit["platforms"]},
            limit["title"],
        )
        for name, limit in LIMITS.items()
    ]

def _tools():
    tools = {}
    for record in SUPPORT_RECORDS:
        name = record["tool"]
        reasons = {
            platform: unsupported[name]
            for platform, unsupported in UNSUPPORTED_TOOLS.items()
            if name in unsupported
        } | record.get("unsupported", {})
        if reasons:
            tools[(record["family"], name)] = "Tool {{ family: {}, name: {}, platforms: &{}, reasons: {} }}".format(
                json.encode(record["family"]),
                json.encode(name),
                json.encode(record["platforms"]),
                _reasons(reasons),
            )
    return tools.values()

def _unsupported_rs_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".rs")
    languages = [
        _subject(name, manifest["platforms"], manifest.get("unsupported", {}), manifest["title"])
        for name, manifest in (LANGS | NON_LANGUAGES).items()
    ]
    ctx.actions.write(out, "\n".join([
        "pub type Reasons = &'static [(&'static str, &'static str)];",
        "",
        "pub const HUB_TOOLS: &[Subject] = &[{}];".format(", ".join(_hub_tools())),
        "pub const LANGUAGES: &[Subject] = &[{}];".format(", ".join(languages)),
        "pub const LIMITS: &[Subject] = &[{}];".format(", ".join(_limits())),
        "pub const TOOLS: &[Tool] = &[{}];".format(", ".join(_tools())),
        "",
        "#[derive(Clone, Copy, Debug)]",
        "pub struct Subject {",
        "    pub name: &'static str,",
        "    pub platforms: &'static [&'static str],",
        "    pub reasons: Reasons,",
        "    pub title: &'static str,",
        "}",
        "",
        "#[derive(Clone, Copy, Debug)]",
        "pub struct Tool {",
        "    pub family: &'static str,",
        "    pub name: &'static str,",
        "    pub platforms: &'static [&'static str],",
        "    pub reasons: Reasons,",
        "}",
        "",
    ]))
    return [DefaultInfo(files = depset([out]))]

unsupported_rs = rule(
    implementation = _unsupported_rs_impl,
    doc = "Writes the unsupported platforms of languages, limited rules and tools, with their reasons, as Rust constants.",
)
