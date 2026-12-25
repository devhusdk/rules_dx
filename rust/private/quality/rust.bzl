"""Rust real quality aspects."""

load("@rules_rust//rust:defs.bzl", _rust_common = "rust_common")
load("@rules_rust//rust/private:providers.bzl", "ProcMacroExecInfo")
load("//core/modules:versions.bzl", "RUST_EDITION")
load("//core/quality:family_hooks.bzl", "upstream_files")
load("//core/quality:pipeline.bzl", "generated_source_paths", "prune_tool_generated_sources")
load("//core/quality:real_core.bzl", "real_config", "real_context", "real_make_aspect", "real_member")
load("//rust/private/quality:rust_clippy.bzl", "DxClippyInfo", "dx_clippy_aspect")
load("//rust/private/quality:rust_rustc.bzl", "DxRustcInfo", "dx_rustc_aspect")
load("//rust/private/toolchain:bindings.bzl", "RUST_TOOLCHAIN_TYPE", "rust_toolchain_runtime_files", "rust_toolchain_rustc", "rust_toolchain_toolchains", "rust_toolchain_tools")

visibility(["//core/quality", "//core/quality/testdata", "//rust/tests", "//tools/testing/conformance", "@dx_quality//..."])

TOOLS = {
    "clippy": {
        "kind": "toolchain",
        "resources": "heavy",
        "toolchain_file": "clippy_driver",
    },
    "rustc": {
        "kind": "toolchain",
        "resources": "heavy",
        "toolchain_file": "rustc",
    },
    "rustfmt": {
        "kind": "toolchain",
        "resources": "tiny",
        "toolchain_file": "rustfmt",
    },
}

_SHARD_TOOLCHAINS = rust_toolchain_toolchains(mandatory = False)

SHARD_SPECS = {
    "real_rust_format": {
        "toolchains": _SHARD_TOOLCHAINS,
    },
    "real_rust_lint": {
        "doc": "Additive Rust lint family aspect (delegated Clippy).",
        "requires": [dx_clippy_aspect],
        "toolchains": _SHARD_TOOLCHAINS,
    },
    "real_rust_typecheck": {
        "doc": "Additive Rust typecheck family aspect (delegated rustc).",
        "requires": [dx_rustc_aspect],
        "toolchains": _SHARD_TOOLCHAINS,
    },
}

_HARNESS_TOOLS = {"lint": "clippy", "typecheck": "rustc"}

def merge_inherited_sources(direct_sources, inherited, class_id):
    """Adds inherited in-workspace .rs sources to a copy of direct_sources."""
    merged = {k: v.to_list() for k, v in direct_sources.items()}
    seen = {}
    for files in merged.values():
        for f in files:
            seen[f.path] = True
    added = []
    for f in inherited:
        if not f.is_source or f.extension != "rs" or f.owner.repo_name != "":
            continue
        if f.path in seen:
            continue
        seen[f.path] = True
        added.append(f)
    if added:
        merged[class_id] = merged.get(class_id, []) + added
    return {k: depset(v) for k, v in merged.items()}

def _rustfmt_hook(target, _ctx, resolved, _capability, what, shared):
    if not shared.has_toolchain:
        fail(what + ": rustfmt needs the Rust family aspect")
    if _rust_common.crate_info in target:
        edition = target[_rust_common.crate_info].edition
    elif _rust_common.test_crate_info in target:
        edition = target[_rust_common.test_crate_info].crate.edition
    else:
        edition = RUST_EDITION
    generated = generated_source_paths(shared.direct_files)
    pruned = None
    if len(generated) > 0:
        pruned = prune_tool_generated_sources(resolved, generated, "rustfmt")
    return real_context(resolved = pruned, options = {"edition": edition})

def _crate_deps_files(target, ctx, tool):
    """Writes the crate name to dependency target map that places unused-dependency findings."""
    if ctx.label.workspace_name or _rust_common.crate_info not in target:
        return []
    if "dx-keep" in ctx.rule.attr.tags:
        return []
    deps = {}
    for attr_name in ["deps", "proc_macro_deps"]:
        for dep in getattr(ctx.rule.attr, attr_name, []):
            if _rust_common.crate_info in dep:
                deps[dep[_rust_common.crate_info].name] = dep.label.name
    if not deps:
        return []
    line = json.encode({
        "$message_type": "dx_crate_deps",
        "crate": target[_rust_common.crate_info].name,
        "deps": deps,
        "package": ctx.label.package,
        "target": ctx.label.name,
    })
    out = ctx.actions.declare_file(ctx.label.name + "." + tool + ".dx_crate_deps.json")
    ctx.actions.write(out, line + "\n")
    return [out]

def _linked_sources_files(target, ctx, tool):
    """Writes the checked-in and generated inputs of a crate that rules_rust compiles from bin, which tells them apart in the paths rustc prints: under coverage those leave out bin."""
    if _rust_common.crate_info in target:
        crate = target[_rust_common.crate_info]
    elif _rust_common.test_crate_info in target:
        crate = target[_rust_common.test_crate_info].crate
    else:
        return []
    inputs = crate.srcs.to_list() + crate.compile_data.to_list()
    if all([f.is_source for f in inputs]):
        return []
    declared = target[DxClippyInfo].sources if DxClippyInfo in target else []
    data = [f for dep in crate.compile_data_targets.to_list() for f in dep[DefaultInfo].files.to_list()]
    paths = {f.short_path: True for f in declared + data if f.is_source and f.owner.repo_name == ""}
    generated = {f.short_path: True for f in inputs if not f.is_source and f.owner.repo_name == "" and f.short_path not in paths}
    if not paths and not generated:
        return []
    out = ctx.actions.declare_file(ctx.label.name + "." + tool + ".dx_linked_sources.json")
    ctx.actions.write(out, json.encode({
        "$message_type": "dx_linked_sources",
        "generated": sorted(generated),
        "paths": sorted(paths),
    }) + "\n")
    return [out]

def _clippy_hook(target, ctx, _resolved, _capability, what, shared):
    if not shared.has_toolchain:
        fail(what + ": clippy needs the Rust family aspect")
    diagnostics = []
    if DxClippyInfo in target and target[DxClippyInfo].diagnostics:
        diagnostics = target[DxClippyInfo].diagnostics + _crate_deps_files(target, ctx, "clippy") + _linked_sources_files(target, ctx, "clippy")
    return real_context(upstream = diagnostics, late_inputs = diagnostics, delegated = len(diagnostics) > 0)

def _rustc_hook(target, ctx, _resolved, _capability, what, shared):
    if not shared.has_toolchain:
        fail(what + ": rustc needs the Rust family aspect")
    diagnostics = []
    if DxRustcInfo in target and target[DxRustcInfo].diagnostics:
        info = target[DxRustcInfo]
        diagnostics = info.diagnostics + ([] if info.from_clippy else _crate_deps_files(target, ctx, "rustc")) + _linked_sources_files(target, ctx, "rustc")
    return real_context(upstream = diagnostics, late_inputs = diagnostics, delegated = len(diagnostics) > 0)

def _rust_sources(target, ctx):
    if _rust_common.crate_info not in target and _rust_common.test_crate_info not in target:
        return None
    if ProcMacroExecInfo in target:
        return upstream_files(target[_rust_common.crate_info].srcs.to_list(), "rust")
    return upstream_files(getattr(ctx.rule.files, "srcs", None), "rust")

def harness_sources(target, capability, direct_sources):
    """Returns struct(sources, tool): a lint's or typecheck's direct sources plus its Rust test crate harness sources, and the delegated tool that reads the harness compile; None when there is no harness."""
    if capability not in _HARNESS_TOOLS:
        return None
    harness = None
    if _rust_common.test_crate_info in target:
        harness = target[_rust_common.test_crate_info].crate
    elif _rust_common.crate_info in target and target[_rust_common.crate_info].is_test:
        harness = target[_rust_common.crate_info]
    if harness == None:
        return None
    inherited = harness.srcs.to_list()
    for provider in [DxClippyInfo, DxRustcInfo]:
        if provider in target:
            inherited = inherited + target[provider].sources
    return struct(
        sources = merge_inherited_sources(direct_sources, inherited, "rust"),
        tool = _HARNESS_TOOLS[capability],
    )

def _toolchain_file(ctx, name):
    """Returns one tool file from the resolved Rust toolchains."""
    if name == "rustc":
        return rust_toolchain_rustc(ctx)
    clippy_driver, rustfmt = rust_toolchain_tools(ctx)
    return clippy_driver if name == "clippy_driver" else rustfmt

HOOK_ORDER = ["rustfmt", "clippy", "rustc"]

HOOKS = {
    "rustfmt": _rustfmt_hook,
    "clippy": _clippy_hook,
    "rustc": _rustc_hook,
}

RECOGNIZER = _rust_sources

TOOLCHAIN = struct(type = RUST_TOOLCHAIN_TYPE, file = _toolchain_file, files = ["clippy_driver", "rustc", "rustfmt"], runtime_files = rust_toolchain_runtime_files)

_CFG = real_config(
    tools = TOOLS,
    shard_specs = SHARD_SPECS,
    shard = "rust",
    hook_order = HOOK_ORDER,
    context_hooks = HOOKS,
    source_recognizers = [RECOGNIZER],
    harness_sources = harness_sources,
    toolchain = TOOLCHAIN,
)

MEMBER = real_member(_CFG, follows_crate = True)

real_rust_format_aspect = real_make_aspect(_CFG, "real_rust_format")

real_rust_lint_aspect = real_make_aspect(_CFG, "real_rust_lint")

real_rust_typecheck_aspect = real_make_aspect(_CFG, "real_rust_typecheck")
