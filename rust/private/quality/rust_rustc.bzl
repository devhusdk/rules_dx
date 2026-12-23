"""Metadata-only rustc diagnostics for dx typecheck."""

load("@bazel_skylib//lib:structs.bzl", "structs")
load("@rules_cc//cc:find_cc_toolchain.bzl", "use_cc_toolchain")
load("@rules_rust//rust:defs.bzl", "rust_common")
load("@rules_rust//rust/private:providers.bzl", "LintsInfo")
load("@rules_rust//rust/private:rust.bzl", "get_rust_test_flags")
load("@rules_rust//rust/private:rustc.bzl", "collect_deps", "collect_inputs", "construct_arguments", "get_error_format")
load("@rules_rust//rust/private:utils.bzl", "determine_output_hash", "find_cc_toolchain", "find_toolchain")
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

def _metadata_action(ctx, crate_info):
    """Declares the RustcCheck action, which stages no linker inputs or dependency sources because it only writes diagnostics."""
    toolchain = find_toolchain(ctx)
    cc_toolchain, feature_configuration = find_cc_toolchain(ctx)
    diagnostics = ctx.actions.declare_file(ctx.label.name + ".dx_rustc/diagnostics", sibling = crate_info.output)
    fields = structs.to_dict(crate_info)
    fields["output"] = diagnostics
    fields["rustc_output"] = diagnostics
    crate_info = rust_common.create_crate_info(**fields)

    dep_info, build_info, _ = collect_deps(
        deps = crate_info.deps.to_list(),
        proc_macro_deps = crate_info.proc_macro_deps.to_list(),
        aliases = crate_info.aliases,
        extra_named_deps = crate_info.extra_named_deps,
    )
    rust_flags = get_rust_test_flags(ctx.rule.attr) if crate_info.is_test else []
    lint_files = []
    lint_config = getattr(ctx.rule.attr, "lint_config", None)
    if lint_config:
        rust_flags = rust_flags + lint_config[LintsInfo].rustc_lint_flags
        lint_files = lint_config[LintsInfo].rustc_lint_files

    inputs, out_dir, build_env_files, build_flags_files, linkstamp_outs, ambiguous_libs = collect_inputs(
        ctx,
        ctx.rule.file,
        ctx.rule.files,
        depset([]),
        toolchain,
        cc_toolchain,
        feature_configuration,
        crate_info,
        dep_info,
        build_info,
        lint_files,
        depend_on_metadata = True,
        experimental_use_cc_common_link = True,
        include_transitive_srcs = False,
    )
    args, env = construct_arguments(
        ctx = ctx,
        attr = ctx.rule.attr,
        file = ctx.file,
        toolchain = toolchain,
        tool_file = toolchain.rustc,
        cc_toolchain = cc_toolchain,
        feature_configuration = feature_configuration,
        crate_info = crate_info,
        dep_info = dep_info,
        linkstamp_outs = linkstamp_outs,
        ambiguous_libs = ambiguous_libs,
        output_hash = determine_output_hash(crate_info.root, ctx.label),
        rust_flags = rust_flags,
        out_dir = out_dir,
        build_env_files = build_env_files,
        build_flags_files = build_flags_files,
        emit = ["dep-info", "metadata"],
        depend_on_metadata = True,
        skip_expanding_rustc_env = True,
        use_json_output = True,
        error_format = get_error_format(ctx.attr, "_error_format"),
    )
    ctx.actions.run(
        executable = ctx.executable._process_wrapper,
        inputs = inputs,
        outputs = [diagnostics],
        env = env,
        tools = [toolchain.rustc],
        arguments = args.all,
        mnemonic = "RustcCheck",
        progress_message = "Checking Rust %{label}",
        toolchain = "@rules_rust//rust:toolchain_type",
        execution_requirements = {"supports-path-mapping": ""} if args.supports_path_mapping else None,
    )
    return diagnostics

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
    return [DxRustcInfo(diagnostics = [_metadata_action(ctx, crate_info)], from_clippy = False, sources = sources)]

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
