"""Ruby real quality aspects."""

load("@rules_ruby//ruby/private:providers.bzl", "BundlerInfo", "RubyFilesInfo")
load("//core:rlocation.bzl", "external_path")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member")

visibility(["//core/quality/testdata", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "sorbet": {
        "fallback": "@rules_dx//config:tool_sorbet_default",
        "kind": "setting",
        "resources": "medium",
    },
    "rubocop": {
        "kind": "executable",
        "resources": "medium",
    },
}

_GEM_SOURCES = [("lib", "rb"), ("rbi", "rbi")]

def _sorbet_dep_line(f):
    if not f.path.endswith((".rb", ".rbi")):
        return None
    return "dx-sorbet/dep/" + external_path(f.short_path) + "\t" + f.path

def _sorbet_gem_lines(bundle, expander):
    lines = []
    for f in expander.expand(bundle):
        (_, _, gem_path) = f.short_path.removeprefix(bundle.short_path).partition("/gems/")
        parts = gem_path.split("/")
        if len(parts) > 2 and (parts[1], f.extension) in _GEM_SOURCES:
            lines.append("dx-sorbet/gem/" + parts[0] + "/" + external_path(f.short_path) + "\t" + f.path)
    return lines

def _sorbet_hook(target, _ctx, _resolved, _capability, _what, _shared):
    if RubyFilesInfo not in target:
        return real_context()
    info = target[RubyFilesInfo]
    bundles = depset([dep[BundlerInfo].path for dep in info.transitive_deps.to_list() if BundlerInfo in dep])
    return real_context(dep_lists = [
        (info.transitive_srcs, _sorbet_dep_line),
        (bundles, _sorbet_gem_lines),
    ])

HOOK_ORDER = ["sorbet"]

HOOKS = {"sorbet": _sorbet_hook}

_CFG = real_config(
    tools = TOOLS,
    shard = "ruby",
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_ruby_format_aspect = real_make_aspect(_CFG, "real_ruby_format")

real_ruby_lint_aspect = real_make_aspect(_CFG, "real_ruby_lint")

real_ruby_typecheck_aspect = real_make_aspect(_CFG, "real_ruby_typecheck")
