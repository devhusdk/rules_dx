"""Local-first crates.io publisher for dx deploy."""

load("//core:rlocation.bzl", "rlocation_path")
load("//core/modules:lock_registry.bzl", "LOCK_REGISTRY")
load(":api_compat.bzl", "API_COMPAT_ATTRS", "api_compat_error")
load(":config.bzl", "DEPLOY_TOOL", "DxRegistryArtifactsInfo", "deploy_attrs", "deploy_config", "deploy_identity", "deployment_budget")
load(":deployment.bzl", "deployment")
load(":validate_crates.bzl", "crates_name_error", "crates_version_error")

visibility("private")

_MANIFEST = LOCK_REGISTRY["cargo"]["manifest"]

def _crates_config_impl(ctx):
    """Writes the deploy config for one crates.io deployment."""
    crate_files = ctx.attr.crate[DefaultInfo].files.to_list()
    if len(crate_files) == 0:
        fail("crates_deploy " + str(ctx.label) + ": crate " +
             str(ctx.attr.crate.label) + " provides no files, want at least one source file")
    rlocs = [rlocation_path(ctx, f) for f in crate_files]
    semver_files = ctx.attr._semver_checks[DefaultInfo].files.to_list()
    semver_rloc = rlocation_path(ctx, semver_files[0]) if semver_files else ""

    crate_dir = ""
    if ctx.attr.api_baseline == "git" and ctx.attr.api_compat != "off":
        manifests = [f for f in crate_files if f.basename == _MANIFEST]
        if len(manifests) == 0:
            fail("crates_deploy " + str(ctx.label) + ": api_baseline = \"git\" needs a " + _MANIFEST + " in crate " +
                 str(ctx.attr.crate.label))
        manifest = manifests[0]
        if not manifest.is_source:
            fail("crates_deploy " + str(ctx.label) + ": api_baseline = \"git\" needs a checked-in " + _MANIFEST + ", " +
                 "but " + manifest.short_path + " is generated; use api_baseline = \"registry\"")
        if manifest.owner.workspace_name != "":
            fail("crates_deploy " + str(ctx.label) + ": api_baseline = \"git\" needs a " + _MANIFEST + " in this " +
                 "repository, but " + manifest.short_path + " comes from an external repository")
        crate_dir = manifest.short_path.rpartition("/")[0]

    return deploy_config(
        ctx,
        "crates",
        {
            "crate_dir": crate_dir,
            "crate_name": ctx.attr.crate_name,
            "api_baseline": ctx.attr.api_baseline,
            "api_compat": ctx.attr.api_compat,
            "cargo_rloc": rlocation_path(ctx, ctx.file._cargo),
            "crate_rlocs": rlocs,
            "rustc_rloc": rlocation_path(ctx, ctx.file._rustc),
            "rustdoc_rloc": rlocation_path(ctx, ctx.file._rustdoc),
            "semver_checks_rloc": semver_rloc,
            "version": ctx.attr.version,
        },
        ctx.runfiles(files = crate_files + semver_files + ctx.files._cargo + ctx.files._rustc + ctx.files._rustdoc + ctx.files._rust_stdlib).merge_all([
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
    attrs = API_COMPAT_ATTRS | {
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
        "_semver_checks": attr.label(
            default = Label("//deploy/private/pins:cargo_semver_checks"),
            allow_files = True,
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

def crates_deploy(name, crate, package = "", version = "", build_mode = "release", api_compat = "fail", api_baseline = "registry", sbom = None, size_budget = None, tags = None, visibility = None, testonly = False, target_compatible_with = None):
    """Publishes staged crate sources as a local-first crates.io deployment."""
    attrs = deploy_attrs(tags, visibility, testonly, target_compatible_with)
    pkg, version = deploy_identity(name, package, version, crates_name_error, crates_version_error)

    api_error = api_compat_error("crates_deploy", api_compat, api_baseline)
    if api_error != "":
        fail(api_error + " (in " + native.package_name() + ":" + name + ")")
    config_target = name + "_config"
    _crates_config(
        name = config_target,
        crate = crate,
        crate_name = pkg,
        version = version,
        api_compat = api_compat,
        api_baseline = api_baseline,
        **attrs
    )

    deployment(
        name = name,
        sbom = sbom,
        config = ":" + config_target,
        deploy = DEPLOY_TOOL,
        build_mode = build_mode,
        **(deployment_budget(name, size_budget, [crate]) | attrs)
    )
