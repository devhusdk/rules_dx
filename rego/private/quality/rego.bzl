"""Rego real quality aspects."""

load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member", "real_resolve_list")
load("//rego/private:providers.bzl", "RegoInfo")

visibility(["//core/quality/testdata", "//tools/testing/conformance"])

TOOLS = {
    "opa": {
        "kind": "file",
        "resources": "tiny",
    },
    "regal": {
        "env": [["REGAL_DISABLE_VERSION_CHECK", "1"]],
        "kind": "file",
        "resources": "light",
    },
}

_V1_SYNTAX_RULES = [
    "use-contains",
    "use-if",
    "use-rego-v1",
]

def _is_v0(target):
    return RegoInfo in target and target[RegoInfo].rego_version == 0

def _opa_hook(target, _ctx, _resolved, _capability, _what, _shared):
    if RegoInfo not in target:
        return real_context()
    return real_context(
        resolve_lists = [real_resolve_list(target[RegoInfo].transitive_srcs, ["rego"])],
        options = {"args": ["--v0-compatible"]} if _is_v0(target) else {},
    )

def _regal_hook(target, _ctx, _resolved, _capability, _what, _shared):
    if not _is_v0(target):
        return real_context()
    return real_context(options = {"args": ["--disable=" + rule for rule in _V1_SYNTAX_RULES]})

HOOK_ORDER = [
    "opa",
    "regal",
]

HOOKS = {
    "opa": _opa_hook,
    "regal": _regal_hook,
}

_CFG = real_config(
    tools = TOOLS,
    shard = "rego",
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_rego_format_aspect = real_make_aspect(_CFG, "real_rego_format")

real_rego_lint_aspect = real_make_aspect(_CFG, "real_rego_lint")

real_rego_typecheck_aspect = real_make_aspect(_CFG, "real_rego_typecheck")
