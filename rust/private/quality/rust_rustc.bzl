"""Metadata-only rustc diagnostics for dx typecheck."""

load("@rules_cc//cc:find_cc_toolchain.bzl", "use_cc_toolchain")
load("@rules_rust//rust:defs.bzl", "rust_check_action", "rust_common")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//rust/private/quality:rust_clippy.bzl", "DxClippyInfo", "dx_clippy_aspect", "forwarded_info")
load("//rust/private/toolchain:bindings.bzl", "RUST_TOOLCHAIN_TYPE")

visibility(["//rust/tests"])

DxRustcInfo = provider(
    doc = "The rustc diagnostics dx typecheck reads for a crate.",
    fields = {
        "diagnostics": "list of File",
        "from_clippy": "bool: diagnostics is the Clippy output, which also holds clippy and unused dependency findings",
        "sources": "list of File: the sources of DxClippyInfo",
    },
)

def _dx_rustc_aspect_impl(target, ctx):
    forwarded = forwarded_info(ctx.rule.attr, DxRustcInfo)
    if forwarded != None:
        return [forwarded]
    sources = target[DxClippyInfo].sources if DxClippyInfo in target else []
    if DxClippyInfo in target and target[DxClippyInfo].diagnostics:
        return [DxRustcInfo(diagnostics = target[DxClippyInfo].diagnostics, from_clippy = True, sources = sources)]
    if OutputGroupInfo not in target:
        return [DxRustcInfo(diagnostics = [], from_clippy = False, sources = sources)]
    groups = target[OutputGroupInfo]
    if hasattr(groups, "rustc_rmeta_output"):
        return [DxRustcInfo(diagnostics = groups.rustc_rmeta_output.to_list(), from_clippy = False, sources = sources)]
    if not hasattr(groups, "rustc_output"):
        return [DxRustcInfo(diagnostics = [], from_clippy = False, sources = sources)]
    crate_info = _crate_info(target)
    if not crate_info or not (crate_info.is_test or crate_info.type == "bin") or target.label.repo_root.startswith("external"):
        return [DxRustcInfo(diagnostics = groups.rustc_output.to_list(), from_clippy = False, sources = sources)]
    diagnostics = ctx.actions.declare_file(ctx.label.name + ".dx_rustc/diagnostics", sibling = crate_info.output)
    rust_check_action(ctx, crate_info, diagnostics, process_wrapper = ctx.executable._process_wrapper)
    return [DxRustcInfo(diagnostics = [diagnostics], from_clippy = False, sources = sources)]

def _crate_info(target):
    if rust_common.crate_info in target:
        return target[rust_common.crate_info]
    if rust_common.test_crate_info in target:
        return target[rust_common.test_crate_info].crate
    return None

dx_rustc_aspect = aspect(
    implementation = _dx_rustc_aspect_impl,
    attr_aspects = ["upstream", "wasm_file"],
    propagation_predicate = language_helper_admits("rust"),
    doc = "Keeps a crate's rustc JSON diagnostics, from Clippy when Clippy runs.",
    fragments = ["cpp"],
    attrs = {
        "_error_format": attr.label(default = "@rules_rust//rust/settings:error_format"),
        "_extra_rustc_flag": attr.label(default = "@rules_rust//rust/settings:extra_rustc_flag"),
        "_extra_rustc_flags": attr.label(default = "@rules_rust//rust/settings:extra_rustc_flags"),
        "_per_crate_rustc_flag": attr.label(default = "@rules_rust//rust/settings:per_crate_rustc_flag"),
        "_process_wrapper": attr.label(default = "@rules_rust//util/process_wrapper", executable = True, cfg = "exec"),
    },
    provides = [DxRustcInfo],
    requires = [dx_clippy_aspect],
    required_providers = [
        [rust_common.crate_info],
        [rust_common.test_crate_info],
    ],
    toolchains = [RUST_TOOLCHAIN_TYPE] + use_cc_toolchain(mandatory = False),
)
