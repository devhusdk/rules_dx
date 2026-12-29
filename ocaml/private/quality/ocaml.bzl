"""OCaml real quality aspects."""

load("//core/quality:compile_check.bzl", "compile_check_aspect", "compile_check_hook")
load("//core/quality:family_hooks.bzl", "stage", "without", "without_paths")
load("//core/quality:pipeline.bzl", "real_request_tool_env")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member")
load("//ocaml/private:providers.bzl", "OCamlCmtInfo")

visibility(["//core/quality/testdata", "//ocaml/tests", "//tools/testing/conformance"])

TOOLS = {
    "ocaml": {
        "kind": "upstream",
        "resources": "heavy",
    },
    "zanuda": {
        "kind": "executable",
        "resources": "light",
    },
    "topiary": {
        "kind": "executable",
        "resources": "light",
    },
}

SHARD_SPECS = {
    "real_ocaml_lint": {
        "doc": "Additive OCaml lint family aspect (zanuda; target-coupled via OCamlCmtInfo).",
        "extra_attrs": {
            "_ocaml_stdlib": helper_attr("ocaml_stdlib"),
        },
    },
    "real_ocaml_typecheck": {
        "doc": "Additive OCaml typecheck family aspect (ocamlc -stop-after typing replay of the compile action).",
        "requires": [compile_check_aspect],
    },
}

def _zanuda_hook(target, ctx, resolved, _capability, what, _shared):
    if OCamlCmtInfo not in target:
        fail(what + ": zanuda needs OCamlCmtInfo, which only the rules of @rules_dx//ocaml:defs.bzl that compile OCaml sources provide")
    listed = {}
    rewritten = {}
    for entry in target[OCamlCmtInfo].owned:
        for source, kind, tree in [(entry.source, "impl", entry.cmt), (entry.signature, "intf", entry.cmti)]:
            if not source or not tree:
                continue
            if entry.rewritten:
                rewritten[source.short_path] = True
            else:
                listed[source.short_path] = (kind, tree)
    if not listed and not rewritten:
        return without(resolved, "zanuda", "it reads the .cmt and .cmti files, which the target does not write; drop -no-bin-annot from its opts to check them")
    resolved, notes = without_paths(resolved, "zanuda", rewritten, "it cannot tell the code a ppx generates from yours; move code that does not need it to a module without ppx")
    tool_files = []
    inputs = []
    for step in resolved:
        if step["tool"] != "zanuda":
            continue
        for ws_path in step["sources"]:
            if ws_path not in listed:
                fail(what + ": zanuda has no .cmt or .cmti for " + ws_path)
            (kind, tree) = listed[ws_path]
            stage(tool_files, inputs, "dx-zanuda/%s/%s.%s" % (kind, ws_path, tree.extension), tree)
    stdlib = helper_target(ctx.attr._ocaml_stdlib).files.to_list()
    inputs.extend(stdlib)

    env = [real_request_tool_env("OCAMLLIB", stdlib[0].dirname)] if len(stdlib) > 0 else []
    return real_context(tool_files = tool_files, inputs = inputs, env = env, resolved = resolved, notes = notes)

HOOK_ORDER = ["ocaml", "zanuda"]

HOOKS = {"ocaml": compile_check_hook("ocaml"), "zanuda": _zanuda_hook}

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "ocaml",
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
)

MEMBER = real_member(_CFG)

real_ocaml_format_aspect = real_make_aspect(_CFG, "real_ocaml_format")

real_ocaml_lint_aspect = real_make_aspect(_CFG, "real_ocaml_lint")

real_ocaml_typecheck_aspect = real_make_aspect(_CFG, "real_ocaml_typecheck")
