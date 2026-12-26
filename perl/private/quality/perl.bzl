"""Perl real quality aspects."""

load("//core/quality:carried_tools.bzl", "carried_tools_aspect")
load("//core/quality:family_hooks.bzl", "upstream_files")
load("//core/quality:real_core.bzl", "real_config", "real_make_aspect", "real_member", "real_target_tool")
load("//perl/private:source_specs.bzl", "PERL_PROGRAM_SPECS", "PERL_SOURCE_SPECS")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "perlcritic": {
        "kind": "setting",
        "resources": "light",
        "target_tool": real_target_tool("perl_library, perl_binary or perl_test", "@rules_dx//perl:defs.bzl", "@rules_dx//config:tool_perlcritic_default"),
    },
    "perltidy": {
        "kind": "setting",
        "resources": "light",
        "target_tool": real_target_tool("perl_library, perl_binary or perl_test", "@rules_dx//perl:defs.bzl", "@rules_dx//config:tool_perltidy_fallback"),
    },
}

_KINDS = ["perl_binary", "perl_library", "perl_test"]

perl_carried_tools_aspect = carried_tools_aspect([Label("//perl/private:defs.bzl")], TOOLS, _KINDS)

SHARD_SPECS = {
    "real_perl_" + capability: {"capability": capability, "requires": [perl_carried_tools_aspect]}
    for capability in ["format", "lint"]
}

def _perl_sources(_target, ctx):
    """Recognizes a plain perl_library, perl_binary or perl_test; the main script of the last two is Perl also without an extension."""
    if ctx.rule.kind not in _KINDS:
        return None
    srcs = ctx.rule.files.srcs
    if ctx.rule.kind == "perl_library":
        return upstream_files(srcs, "perl", PERL_SOURCE_SPECS)
    main = ctx.rule.files.main or (srcs if len(srcs) == 1 else [])
    files = main + [f for f in srcs if f.extension != ""]
    return upstream_files({f: True for f in files}.keys(), "perl", PERL_PROGRAM_SPECS)

RECOGNIZER = _perl_sources

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "perl",
    source_recognizers = [RECOGNIZER],
)

MEMBER = real_member(_CFG)

real_perl_format_aspect = real_make_aspect(_CFG, "real_perl_format")

real_perl_lint_aspect = real_make_aspect(_CFG, "real_perl_lint")
