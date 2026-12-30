"""Clippy for dx lint that reports unused crate dependencies."""

load("@bazel_skylib//lib:structs.bzl", "structs")
load("@bazel_skylib//rules:common_settings.bzl", "BuildSettingInfo")
load("@rules_cc//cc:find_cc_toolchain.bzl", "use_cc_toolchain")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("@rules_rust//rust:defs.bzl", "rust_clippy_action", "rust_common")
load("@rules_rust//rust/private:clippy.bzl", "ClippyFlagsInfo")
load("@rules_rust//rust/private:providers.bzl", "ProcMacroExecInfo")
load("@rules_rust//rust/private:rustc.bzl", "get_error_format")
load("@rules_rust//rust/settings:incompatible.bzl", "IncompatibleFlagInfo")
load("//core/quality:sources.bzl", "language_helper_admits", "single_target")
load("//rust/private/toolchain:bindings.bzl", "CLIPPY_TOOLCHAIN_TYPE", "RUST_TOOLCHAIN_TYPE")

visibility(["//core/quality", "//rust/private", "//rust/tests"])

DxClippyInfo = provider(
    doc = "The JSON clippy diagnostics dx lint reads for a crate, and the crate as the Clippy of its dependents reads it.",
    fields = {
        "deps": "dict of Label to DxClippyInfo: the info of each library the crate depends on, by crate owner",
        "diagnostics": "list of File",
        "sources": "list of File: the srcs of the target and of a test's crate as declared; rules_rust compiles links to them when a source or compile_data file is generated",
        "plain_only": "bool: the crate's rustc metadata was built against a library that has a variant, so a dependent's Clippy reads every library's rustc metadata",
        "variant": "DepVariantInfo or None: the library with the .rmeta its Clippy writes as metadata, built against the variants of its dependencies",
    },
)

DxClippyFlagsInfo = provider(
    doc = "The Clippy flags of the shipped config and the command line, by the kind of crate they lint.",
    fields = {
        "flags": "list of string: the flags of a crate that ships",
        "test_flags": "list of string: flags without the lints in TEST_EXEMPT_LINTS, for a test or testonly crate",
    },
)

UNUSED_CRATE_DEPENDENCIES = "--force-warn=unused_crate_dependencies"

PRINT_FULL_TYPES = "--verbose"

# Why: this lint reads the Cargo.toml of the working directory, which is no input of the action, and Clippy hashes that file into the metadata.
ALLOW_UNDECLARED_MANIFEST = "-Aclippy::lint_groups_priority"

UNSAFE_CODE_ALLOWED = Label("//rust/private/quality:unsafe_code_allowed")

ALLOW_UNSAFE_CODE = "-Aunsafe_code"

_FORWARDED_ATTRS = ["upstream", "target_actual", "wasm_file"]

_TESTED_CRATE_ATTRS = ["crate", "wasm"]

TEST_EXEMPT_LINTS = [
    "clippy::exit",
    "clippy::expect_used",
    "clippy::get_unwrap",
    "clippy::indexing_slicing",
    "clippy::panic",
    "clippy::panic_in_result_fn",
    "clippy::string_slice",
    "clippy::unreachable",
    "clippy::unwrap_in_result",
    "clippy::unwrap_used",
]

def _flag_lint(flag):
    for prefix in ["--deny=", "--warn=", "--forbid=", "--force-warn=", "-D", "-W", "-F"]:
        if flag.startswith(prefix):
            return flag[len(prefix):].replace("-", "_")
    return None

def test_crate_flags(flags):
    """Returns flags without those naming a lint in TEST_EXEMPT_LINTS."""
    return [flag for flag in flags if _flag_lint(flag) not in TEST_EXEMPT_LINTS]

def _dx_clippy_flags_impl(ctx):
    flags = (
        ctx.attr._shipped_flags[BuildSettingInfo].value +
        ctx.attr._clippy_flags[ClippyFlagsInfo].clippy_flags +
        ctx.attr._clippy_flag[ClippyFlagsInfo].clippy_flags
    )
    return [DxClippyFlagsInfo(flags = flags, test_flags = test_crate_flags(flags))]

dx_clippy_flags = rule(
    implementation = _dx_clippy_flags_impl,
    doc = "Reads the Clippy flags once per configuration, so the aspect does not filter them again for every test crate.",
    attrs = {
        "_clippy_flag": attr.label(default = "@rules_rust//rust/settings:clippy_flag"),
        "_clippy_flags": attr.label(default = "@rules_rust//rust/settings:clippy_flags"),
        "_shipped_flags": attr.label(default = "//rust/private/quality:shipped_clippy_flags"),
    },
    provides = [DxClippyFlagsInfo],
)

def forwarded_info(attrs, provider):
    """Returns provider from the upstream, target-configured proc macro or wasm_file target this wrapper forwards, else None."""
    for name in _FORWARDED_ATTRS:
        forwarded = single_target(getattr(attrs, name, None))
        if forwarded != None and provider in forwarded:
            return forwarded[provider]
    return None

def _tested_crate_info(ctx):
    """Returns the DxClippyInfo of the crate a test or browser test compiles again, or None."""
    for name in _TESTED_CRATE_ATTRS:
        crate = single_target(getattr(ctx.rule.attr, name, None))
        if type(crate) == "Target" and DxClippyInfo in crate:
            return crate[DxClippyInfo]
    return None

def _library_infos(ctx):
    """Returns the DxClippyInfo of each library dependency the aspect reaches, by crate owner, with those of a test's crate."""
    infos = {}
    tested = _tested_crate_info(ctx)
    if tested != None:
        infos.update(tested.deps)
    for dep in getattr(ctx.rule.attr, "deps", []):
        if DxClippyInfo in dep and rust_common.crate_info in dep and dep[rust_common.crate_info].type != "proc-macro":
            infos[dep[rust_common.crate_info].owner] = dep[DxClippyInfo]
    return infos

def _declared_sources(ctx):
    """Returns the srcs of the target, then those of a test's crate, whose crate_info may only name links to them."""
    sources = list(getattr(ctx.rule.files, "srcs", []))
    tested = _tested_crate_info(ctx)
    if tested != None:
        sources += tested.sources
    return sources

def _reaches_variant(infos):
    return any([info.variant != None or info.plain_only for info in infos.values()])

def _variant_deps(crate_info, infos):
    """Returns crate_info's deps with each library that has a variant replaced by its variant."""
    deps = []
    for dep in crate_info.deps.to_list():
        info = infos.get(dep.crate_info.owner) if dep.crate_info else None
        deps.append(info.variant if info and info.variant else dep)
    return depset(deps)

def _variant(target, crate_info, deps, dep_info, metadata):
    """Returns the DepVariantInfo dependents' Clippy reads for a library whose Clippy writes metadata."""
    fields = structs.to_dict(crate_info)
    fields.update(deps = deps, metadata = metadata, metadata_supports_pipelining = True, output = metadata)
    return rust_common.dep_variant_info(
        build_info = None,
        cc_info = target[CcInfo] if CcInfo in target else None,
        crate_group_info = None,
        crate_info = rust_common.create_crate_info(**fields),
        dep_info = dep_info,
    )

def _forces_unused_dependencies(label, crate_info, infos):
    """Returns whether every dependency of this crate is its own to use: a test, or a binary beside its package's library, shares its package's dependencies."""
    if crate_info.is_test:
        return False
    return crate_info.type != "bin" or not any([owner.repo_name == label.repo_name and owner.package == label.package for owner in infos])

def _dx_clippy_aspect_impl(target, ctx):
    """Runs Clippy on the crate against the Clippy metadata of its libraries, and the rustc metadata of those that write none."""
    forwarded = forwarded_info(ctx.rule.attr, DxClippyInfo)
    if forwarded != None:
        return [forwarded]
    infos = _library_infos(ctx)
    sources = _declared_sources(ctx)
    unlinted = DxClippyInfo(deps = infos, diagnostics = [], plain_only = _reaches_variant(infos), sources = sources, variant = None)
    if OutputGroupInfo in target and hasattr(target[OutputGroupInfo], "clippy_checks"):
        return [unlinted]
    crate_info = rust_clippy_action.get_clippy_ready_crate_info(target, ctx)
    if not crate_info or ProcMacroExecInfo in target:
        return [unlinted]

    plain_only = any([info.plain_only for info in infos.values()])
    out_dir = ctx.label.name + ".dx_clippy"
    deps = crate_info.deps
    metadata = None
    if not plain_only:
        deps = _variant_deps(crate_info, infos)
        if crate_info.type in ("lib", "rlib") and not crate_info.is_test:
            metadata = ctx.actions.declare_file(
                out_dir + "/" + crate_info.output.basename.removesuffix(".rlib") + ".rmeta",
                sibling = crate_info.output,
            )
    diagnostics = ctx.actions.declare_file(out_dir + "/diagnostics", sibling = crate_info.output)

    fields = structs.to_dict(crate_info)
    fields["deps"] = deps
    fields["output"] = diagnostics
    clippy_crate_info = rust_common.create_crate_info(**fields)
    use_clippy_error_format = ctx.attr._incompatible_change_clippy_error_format[IncompatibleFlagInfo].enabled
    error_format = get_error_format(ctx.attr, "_clippy_error_format" if use_clippy_error_format else "_error_format")
    configured = ctx.attr._flags[DxClippyFlagsInfo]
    flags = configured.test_flags if crate_info.is_test or ctx.rule.attr.testonly else configured.flags
    lint_config = getattr(ctx.rule.attr, "lint_config", None)
    if lint_config and lint_config.label == UNSAFE_CODE_ALLOWED:
        flags = flags + [ALLOW_UNSAFE_CODE]
    if _forces_unused_dependencies(ctx.label, crate_info, infos):
        flags = flags + [UNUSED_CRATE_DEPENDENCIES]
    dep_info = rust_clippy_action.action(
        ctx = ctx,
        process_wrapper = ctx.executable._process_wrapper,
        crate_info = clippy_crate_info,
        config = rust_clippy_action.get_clippy_config(ctx, clippy_crate_info),
        cap_at_warnings = True,
        extra_clippy_flags = flags + [PRINT_FULL_TYPES, ALLOW_UNDECLARED_MANIFEST],
        error_format = error_format,
        clippy_diagnostics_file = diagnostics,
        metadata_output = metadata,
    )
    return [DxClippyInfo(
        deps = infos,
        diagnostics = [diagnostics],
        plain_only = metadata == None and _reaches_variant(infos) and crate_info.type != "proc-macro",
        sources = sources,
        variant = _variant(target, crate_info, deps, dep_info, metadata) if metadata else None,
    )]

dx_clippy_aspect = aspect(
    implementation = _dx_clippy_aspect_impl,
    attr_aspects = _TESTED_CRATE_ATTRS + ["deps"] + _FORWARDED_ATTRS,
    propagation_predicate = language_helper_admits("rust"),
    doc = "Runs clippy, with unused_crate_dependencies forced to a warning on libraries and lone binaries, and keeps its JSON diagnostics, which dx lint and the lint tests both read. Each library's Clippy also writes the .rmeta its dependents' Clippy reads, as cargo clippy does, so dx check type-checks a library once.",
    fragments = ["cpp"],
    attrs = {
        "_clippy_error_format": attr.label(default = "@rules_rust//rust/settings:clippy_error_format"),
        "_config": attr.label(allow_single_file = True, default = "@rules_rust//rust/settings:clippy.toml"),
        "_error_format": attr.label(default = "@rules_rust//rust/settings:error_format"),
        "_extra_rustc_flag": attr.label(default = "@rules_rust//rust/settings:extra_rustc_flag"),
        "_flags": attr.label(default = "//rust/private/quality:clippy_flags"),
        "_incompatible_change_clippy_error_format": attr.label(default = "@rules_rust//rust/settings:incompatible_change_clippy_error_format"),
        "_nested_configs": attr.label(allow_files = True, default = "@rules_rust//rust/settings:nested_clippy_configs"),
        "_per_crate_rustc_flag": attr.label(default = "@rules_rust//rust/settings:per_crate_rustc_flag"),
        "_process_wrapper": attr.label(default = "@rules_rust//util/process_wrapper", executable = True, cfg = "exec"),
    },
    provides = [DxClippyInfo],
    required_providers = [
        [rust_common.crate_info],
        [rust_common.test_crate_info],
    ],
    toolchains = [RUST_TOOLCHAIN_TYPE, config_common.toolchain_type(CLIPPY_TOOLCHAIN_TYPE, mandatory = False)] + use_cc_toolchain(mandatory = False),
)
