"""Go real quality aspects."""

load("@rules_go//go:def.bzl", "GoArchive")
load("//core/quality:family_hooks.bzl", "without")
load("//core/quality:real_core.bzl", "real_config", "real_config_flag", "real_context", "real_make_aspect", "real_member")
load("//go/private:go_analysis.bzl", "GO_TOOLCHAIN_TYPE", "GoAnalysisInfo", "go_analysis_aspect", "go_lang_version")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "errcheck": {
        "config": real_config_flag("//config:config_errcheck"),
        "engine": "split",
        "kind": "upstream",
        "resources": "heavy",
        "shard": "go",
        "split_typecheck": True,
    },
    "gofumpt": {
        "engine": "split",
        "fallback": "a gofumpt binary",
        "kind": "setting",
        "resources": "tiny",
        "shard": "go",
    },
    "gotype": {
        "engine": "split",
        "kind": "upstream",
        "resources": "heavy",
        "shard": "go",
        "split_typecheck": True,
    },
    "govet": {
        "config": real_config_flag("//config:config_govet"),
        "engine": "split",
        "kind": "upstream",
        "resources": "heavy",
        "shard": "go",
        "split_typecheck": True,
    },
    "modfmt": {
        "engine": "split",
        "fallback": "a modfmt binary",
        "kind": "setting",
        "resources": "light",
        "shard": "go",
    },
    "staticcheck": {
        "config": real_config_flag("//config:config_staticcheck"),
        "engine": "split",
        "kind": "upstream",
        "resources": "heavy",
        "shard": "go",
        "split_typecheck": True,
    },
}

SHARD_SPECS = {
    "real_go_format": {
        "capability": "format",
        "doc": "Additive Go format family aspect (gofumpt).",
        "shard": "go",
        "toolchains": [config_common.toolchain_type(GO_TOOLCHAIN_TYPE, mandatory = False)],
    },
    "real_go_lint": {
        "capability": "lint",
        "doc": "Additive Go lint family aspect (errcheck, go vet and staticcheck in one dx_golint pass over rules_go packages).",
        "requires": [go_analysis_aspect],
        "shard": "go",
        "toolchains": [config_common.toolchain_type(GO_TOOLCHAIN_TYPE, mandatory = False)],
    },
    "real_go_typecheck": {
        "capability": "typecheck",
        "doc": "Additive Go typecheck family aspect (delegated dx_gotype over rules_go packages).",
        "requires": [go_analysis_aspect],
        "shard": "go",
        "toolchains": [config_common.toolchain_type(GO_TOOLCHAIN_TYPE, mandatory = False)],
    },
}

def _gofumpt_lang(ctx, what):
    """Derives gofumpt -lang from the resolved rules_go SDK."""
    toolchain = ctx.toolchains[GO_TOOLCHAIN_TYPE]
    if toolchain == None:
        fail(what + ": gofumpt needs a registered rules_go Go toolchain to derive -lang")
    version = go_lang_version(toolchain.sdk.version)
    if version == None:
        fail(what + ": gofumpt cannot derive -lang from Go SDK version '" + toolchain.sdk.version + "'; register a Go SDK whose version starts with <major>.<minor>")
    return version

def _go_analysis_hook(tool):
    def _hook(target, _ctx, resolved, _capability, what, _shared):
        if GoAnalysisInfo not in target:
            if GoArchive not in target:
                return without(resolved, tool)
            fail(what + ": " + tool + " needs the Go analysis aspect report for a rules_go target")
        report = target[GoAnalysisInfo].reports[tool]
        return real_context(upstream = [report], late_inputs = [report])

    return _hook

def _gofumpt_hook(_target, ctx, _resolved, _capability, what, _shared):
    return real_context(options = {"edition": _gofumpt_lang(ctx, what)})

HOOK_ORDER = ["errcheck", "gotype", "govet", "staticcheck", "gofumpt"]

HOOKS = {
    "gofumpt": _gofumpt_hook,
} | {tool: _go_analysis_hook(tool) for tool in ["errcheck", "gotype", "govet", "staticcheck"]}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_go_format_aspect = real_make_aspect(_CFG, "real_go_format")

real_go_lint_aspect = real_make_aspect(_CFG, "real_go_lint")

real_go_typecheck_aspect = real_make_aspect(_CFG, "real_go_typecheck")
