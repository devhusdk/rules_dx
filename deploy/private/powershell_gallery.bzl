"""Local-first PowerShell Gallery publisher for dx deploy."""

load("//core:rlocation.bzl", "rlocation_path")
load(":config.bzl", "deploy_attrs", "deploy_config", "deploy_identity")
load(":deployment.bzl", "tool_deployment")
load(":validate_powershell_gallery.bzl", "powershell_gallery_name_error", "powershell_gallery_version_error")

visibility("private")

def _powershell_gallery_config_impl(ctx):
    """Writes the deploy config for one PowerShell Gallery deployment."""
    module_files = ctx.attr.module[DefaultInfo].files.to_list()
    manifest = ctx.attr.module_name + ".psd1"
    if manifest not in [f.basename for f in module_files]:
        fail("powershell_gallery_deploy " + str(ctx.label) + ": module " +
             str(ctx.attr.module.label) + " has no " + manifest + ", want the module manifest")
    pwsh = ctx.attr._pwsh[platform_common.ToolchainInfo]
    runfiles = ctx.runfiles(
        files = module_files + [pwsh.pwsh],
        transitive_files = pwsh.all_files,
    )

    return deploy_config(
        ctx,
        "powershell_gallery",
        {
            "module_name": ctx.attr.module_name,
            "module_rlocs": [rlocation_path(ctx, f) for f in module_files],
            "pwsh_rloc": rlocation_path(ctx, pwsh.pwsh),
            "version": ctx.attr.version,
        },
        runfiles.merge(ctx.attr.module[DefaultInfo].default_runfiles),
    )

_powershell_gallery_config = rule(
    implementation = _powershell_gallery_config_impl,
    doc = "Writes the deploy config for one PowerShell Gallery deployment.",
    attrs = {
        "module": attr.label(
            doc = "Target whose files (the manifest and the module sources) are published by the deployment.",
            allow_files = True,
            mandatory = True,
        ),
        "module_name": attr.string(
            doc = "Name of the module, and of its .psd1 manifest.",
            mandatory = True,
        ),
        "version": attr.string(
            doc = "Version the manifest must pack as, empty to publish the manifest's version.",
        ),
        "_pwsh": attr.label(
            default = Label("@rules_powershell//powershell:current_pwsh_toolchain"),
            cfg = "exec",
        ),
    },
)

def powershell_gallery_deploy(name, module, package = "", version = "", build_mode = "release", sbom = None, size_budget = None, tags = None, visibility = None, testonly = False, target_compatible_with = None):
    """Publishes a staged PowerShell module as a local-first PowerShell Gallery deployment."""
    attrs = deploy_attrs(tags, visibility, testonly, target_compatible_with)
    pkg, version = deploy_identity(name, package, version, powershell_gallery_name_error, powershell_gallery_version_error)

    _powershell_gallery_config(
        name = name + "_config",
        module = module,
        module_name = pkg,
        version = version,
        **attrs,
    )

    tool_deployment(name, [module], build_mode, sbom, size_budget, attrs)
