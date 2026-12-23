"""Deploys of one checked file to a registry that needs only a package name and a version."""

load("//core:rlocation.bzl", "rlocation_path")
load(":config.bzl", "deploy_attrs", "deploy_config", "deploy_identity")
load(":deployment.bzl", "tool_deployment")
load(":validate.bzl", "suffix_error")

visibility("private")

def _single_file_config_impl(ctx):
    """Writes the deploy config for one single-file deployment."""
    file = ctx.file.file
    suffix = ctx.attr.suffix
    error = suffix_error(
        ctx.attr.kind + "_deploy",
        ctx.attr.role,
        file.basename,
        suffix,
        "a non-empty " + suffix + " filename",
        "a filename ending in " + suffix,
    )
    if error != "":
        fail(error + " (in " + str(ctx.label) + ")")
    return deploy_config(
        ctx,
        ctx.attr.kind,
        {
            "deploy_name": ctx.attr.deploy_name,
            "package": ctx.attr.package,
            "version": ctx.attr.version,
            ctx.attr.role + "_rloc": rlocation_path(ctx, file),
        },
        ctx.runfiles(files = [file]),
    )

_single_file_config = rule(
    implementation = _single_file_config_impl,
    doc = "Writes the deploy config for one single-file deployment.",
    attrs = {
        "deploy_name": attr.string(doc = "Deploy target name.", mandatory = True),
        "file": attr.label(
            doc = "The file that is uploaded.",
            allow_single_file = True,
            mandatory = True,
        ),
        "kind": attr.string(doc = "The deploy kind the tool dispatches on.", mandatory = True),
        "package": attr.string(doc = "Package name the deploy config pins.", mandatory = True),
        "role": attr.string(doc = "What the registry calls the file, such as sdist.", mandatory = True),
        "suffix": attr.string(doc = "Ending the file name must have.", mandatory = True),
        "version": attr.string(doc = "Package version the deploy config pins, empty for the one in the file."),
    },
)

def single_file_deploy(name, kind, role, suffix, file, package, version, name_error, version_error, build_mode, sbom, size_budget, tags, visibility, testonly, target_compatible_with):
    """Uploads one file after checking its package name and version."""
    attrs = deploy_attrs(tags, visibility, testonly, target_compatible_with)
    pkg, version = deploy_identity(name, package, version, name_error, version_error)
    _single_file_config(
        name = name + "_config",
        deploy_name = name,
        file = file,
        kind = kind,
        package = pkg,
        role = role,
        suffix = suffix,
        version = version,
        **attrs,
    )
    tool_deployment(name, [file], build_mode, sbom, size_budget, attrs)
