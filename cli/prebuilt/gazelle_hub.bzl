"""Plans the language list and renders the BUILD file of @dx_gazelle."""

load("//core:hub.bzl", "render_config_settings", "render_select")
load(":hub.bzl", "FROM_SOURCE", "KNOWN_CPU", "KNOWN_OS", "PREBUILT_FLAG")

visibility("private")

DISPATCH = Label("//gazelle/dispatch")

_VISIBILITY = """    visibility = [
        "@rules_dx//cli/adopt:__pkg__",
        "@rules_dx//cli/exec_generate:__pkg__",
        "@rules_dx//cli/prebuilt:__pkg__",
        "@rules_dx//dx:__pkg__",
        "@rules_dx//gazelle:__subpackages__",
        "@rules_dx//patches/gazelle/tests:__pkg__",
        "@rules_dx//tools/ci:__pkg__",
        "@rules_dx//tools/testing/consumer:__pkg__",
    ],
"""

def hub_languages(labels):
    """Returns the registered language labels without duplicates, ordered by name, with dispatch last."""
    unique = {}
    for label in labels:
        if label != DISPATCH:
            unique[str(label)] = label
    return sorted(unique.values(), key = lambda label: label.name) + [DISPATCH]

def builds_from_source(plan, modules):
    """Returns whether gazelle builds from source, ignoring every pin and asset."""
    return plan.root or any([m.tags.language for m in modules])

def _gazelle_binary(name, labels, visibility):
    languages = "".join(['        "%s",\n' % label for label in hub_languages(labels)])
    return """gazelle_binary(
    name = "{name}_binary",
    languages = [
{languages}    ],
    tags = ["no-coverage"],
    version = 1,
)

dx_msvc_binary(
    name = "{name}",
    tags = ["no-coverage"],
    upstream = ":{name}_binary",
{visibility})
""".format(name = name, languages = languages, visibility = visibility)

def render_hub_build(labels):
    """Renders the BUILD file with one gazelle_binary of the given languages."""
    return 'load("@gazelle//:def.bzl", "gazelle_binary")\nload("@rules_dx//cli/prebuilt:msvc_binary.bzl", "dx_msvc_binary")\n\n' + _gazelle_binary("gazelle", labels, _VISIBILITY)

def unsupported_message(assets):
    """Returns the failure text for a platform with no gazelle asset."""
    return (
        "dx: no prebuilt gazelle for {os} {cpu}. Prebuilt gazelle exists for: " +
        ", ".join(["{} {}".format(a.os, a.cpu) for a in assets]) +
        ". In your root MODULE.bazel, add dx_gazelle.asset(name, url, sha256, os, cpu) for a gazelle you built," +
        " or build every tool from source with --@rules_dx//config:prebuilt=false, which requires a Go toolchain."
    )

def prebuilt_build(assets, labels):
    """Renders the BUILD file that selects a prebuilt gazelle by os and cpu, or gazelle_source in source mode."""
    lines = [
        'load("@bazel_skylib//rules:native_binary.bzl", "native_binary")',
        'load("@gazelle//:def.bzl", "gazelle_binary")',
        'load("@rules_dx//cli/prebuilt:fail.bzl", "dx_unavailable")',
        'load("@rules_dx//cli/prebuilt:msvc_binary.bzl", "dx_msvc_binary")',
        "",
        "alias(",
        '    name = "gazelle",',
        "    actual = " + render_select([(FROM_SOURCE, ":gazelle_source")] + [(":" + a.key, ":gazelle_" + a.key if a.repo else ":gazelle_source") for a in assets], ":unsupported") + ",",
        _VISIBILITY + ")",
    ]
    for a in assets:
        lines += [
            "",
            render_config_settings({a.key: ["@platforms//os:" + a.os, "@platforms//cpu:" + a.cpu]}, flag_values = {PREBUILT_FLAG: "true"}),
        ]
        if a.repo:
            lines += [
                "",
                "native_binary(",
                '    name = "gazelle_{}",'.format(a.key),
                '    src = "@{}//file:{}",'.format(a.repo, a.exe),
                '    out = "{}/{}",'.format(a.key, a.exe),
                ")",
            ]
    lines += ["", _gazelle_binary("gazelle_source", labels, "").rstrip("\n")]
    lines += [
        "",
        "dx_unavailable(",
        '    name = "unsupported",',
        "    cpu = " + render_select([("@platforms//cpu:" + c, c) for c in KNOWN_CPU], "unknown cpu") + ",",
        "    message = {},".format(json.encode(unsupported_message(assets))),
        "    os = " + render_select([("@platforms//os:" + o, o) for o in KNOWN_OS], "unknown os") + ",",
        ")",
        "",
    ]
    return "\n".join(lines)
