"""Writes the platforms each language, limited rule and tool runs on, and why not on the others, as a Rust source file."""

load("@dx_langs//:langs.bzl", "LANGS", "NON_LANGUAGES")
load("@dx_pins_data//:quality_pins_data.bzl", "quality_data")
load("//core/platforms:limits.bzl", "LIMITS")
load("//core/quality/artifacts:hub.bzl", "EMULATED_TOOLS", "PLATFORM_FALLBACKS", "UNSUPPORTED_TOOLS")
load(":support.bzl", "SUPPORT_PLATFORMS", "SUPPORT_RECORDS")

visibility("private")

def _pinned_platforms():
    """Maps each tool to the platforms of its pinned artifacts."""
    pinned = {}
    for artifact in [a for t in quality_data()["dx_quality_tools"].values() for a in t.values()]:
        pinned.setdefault(artifact["tool"], []).append(artifact["os"] + "_" + artifact["cpu"])
    return pinned

_PINNED_PLATFORMS = _pinned_platforms()

def _tool_platforms(tool):
    """Returns the platforms the pinned artifacts of a tool run on, natively or emulated."""
    pinned = _PINNED_PLATFORMS.get(tool, [])
    platforms = [p for p in pinned if p in SUPPORT_PLATFORMS]
    for platform, source in PLATFORM_FALLBACKS.items():
        if source in pinned and platform not in platforms and tool in EMULATED_TOOLS.get(platform, []):
            platforms.append(platform)
    return sorted(platforms)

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
    return [_subject("tool_" + tool, _tool_platforms(tool), why, tool) for tool, why in reasons.items()]

def _subjects(rows):
    return ", ".join([
        _subject(name, row["platforms"], row.get("unsupported", {}), row["title"])
        for name, row in rows.items()
    ])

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
            tools[(record["family"], name)] = "Tool {{ capability: {}, family: {}, name: {}, platforms: &{}, reasons: {} }}".format(
                json.encode(record["capability"]),
                json.encode(record["family"]),
                json.encode(name),
                json.encode(record["platforms"]),
                _reasons(reasons),
            )
    return tools.values()

def _unsupported_rs_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".rs")
    ctx.actions.write(out, "\n".join([
        "pub type Reasons = &'static [(&'static str, &'static str)];",
        "",
        "pub const HUB_TOOLS: &[Subject] = &[{}];".format(", ".join(_hub_tools())),
        "pub const LANGUAGES: &[Subject] = &[{}];".format(_subjects(LANGS | NON_LANGUAGES)),
        "pub const LIMITS: &[Subject] = &[{}];".format(_subjects(LIMITS)),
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
        "    pub capability: &'static str,",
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
