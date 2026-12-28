"""Local-first crates.io publisher for dx deploy."""

load("//core:rlocation.bzl", "rlocation_path")
load(":config.bzl", "DxRegistryArtifactsInfo", "deploy_attrs", "deploy_config", "deploy_identity")
load(":deployment.bzl", "tool_deployment")
load(":validate_crates.bzl", "crates_name_error", "crates_version_error")

visibility("private")

def _crates_config_impl(ctx):
    """Writes the deploy config for one crates.io deployment."""
    crate_files = ctx.attr.crate[DefaultInfo].files.to_list()
    if len(crate_files) == 0:
        fail("crates_deploy " + str(ctx.label) + ": crate " +
             str(ctx.attr.crate.label) + " provides no files, want at least one source file")
    rlocs = [rlocation_path(ctx, f) for f in crate_files]
    return deploy_config(
        ctx,
        "crates",
        {
            "crate_name": ctx.attr.crate_name,
            "cargo_rloc": rlocation_path(ctx, ctx.file._cargo),
            "crate_rlocs": rlocs,
            "rustc_rloc": rlocation_path(ctx, ctx.file._rustc),
            "rustdoc_rloc": rlocation_path(ctx, ctx.file._rustdoc),
            "version": ctx.attr.version,
        },
        ctx.runfiles(files = crate_files + ctx.files._cargo + ctx.files._rustc + ctx.files._rustdoc + ctx.files._rust_stdlib).merge_all([
            ctx.attr.crate[DefaultInfo].default_runfiles,
            ctx.attr._cargo[DefaultInfo].default_runfiles,
            ctx.attr._rustc[DefaultInfo].default_runfiles,
            ctx.attr._rustdoc[DefaultInfo].default_runfiles,
        ]),
    ) + [DxRegistryArtifactsInfo(
        registry = "crates",
        files = crate_files,
        crate_name = ctx.attr.crate_name,
        version = ctx.attr.version,
    )]

_crates_config = rule(
    implementation = _crates_config_impl,
    doc = "Writes the deploy config for one crates.io deployment.",
    attrs = {
        "crate": attr.label(
            doc = "Crate target whose files are published by the deployment.",
            allow_files = True,
            mandatory = True,
        ),
        "_cargo": attr.label(
            default = Label("@rules_rust//cargo:current_cargo_toolchain"),
            allow_single_file = True,
            cfg = "exec",
        ),
        "_rust_stdlib": attr.label(
            default = Label("@rules_rust//rust/toolchain:current_rust_stdlib_files"),
            allow_files = True,
            cfg = "exec",
        ),
        "_rustc": attr.label(
            default = Label("@rules_rust//rust/toolchain:current_rustc_files"),
            allow_single_file = True,
            cfg = "exec",
        ),
        "_rustdoc": attr.label(
            default = Label("@rules_rust//rust/toolchain:current_rustdoc_files"),
            allow_single_file = True,
            cfg = "exec",
        ),
        "crate_name": attr.string(
            doc = "Name the crate is published under on crates.io.",
            mandatory = True,
        ),
        "version": attr.string(
            doc = "Crate version the manifest must declare, empty to publish the manifest's version.",
        ),
    },
)

def crates_deploy(name, crate, package = "", version = "", build_mode = "release", sbom = None, size_budget = None, tags = None, visibility = None, testonly = False, target_compatible_with = None):
    """Publishes staged crate sources as a local-first crates.io deployment."""
    attrs = deploy_attrs(tags, visibility, testonly, target_compatible_with)
    pkg, version = deploy_identity(name, package, version, crates_name_error, crates_version_error)

    _crates_config(
        name = name + "_config",
        crate = crate,
        crate_name = pkg,
        version = version,
        **attrs,
    )

    tool_deployment(name, [crate], build_mode, sbom, size_budget, attrs)
