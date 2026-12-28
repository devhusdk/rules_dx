"""Local-first Bicep registry publisher for dx deploy."""

load("//core:rlocation.bzl", "rlocation_path")
load("//core/quality:quality_tool.bzl", "quality_tool_single_file")
load(":config.bzl", "deploy_attrs", "deploy_config", "deploy_identity")
load(":deployment.bzl", "tool_deployment")
load(":validate_bicep_registry.bzl", "bicep_registry_host_error", "bicep_registry_repository_error", "bicep_registry_version_error")

visibility("private")

def _bicep_registry_config_impl(ctx):
    """Writes the deploy config for one Bicep registry deployment."""
    module = ctx.file.module
    files = depset(
        [module],
        transitive = [dep[DefaultInfo].files for dep in ctx.attr.deps],
    ).to_list()
    for f in files:
        if f.basename == "bicepconfig.json":
            fail("bicep_registry_deploy " + str(ctx.label) + ": " + f.short_path +
                 " cannot be published; the deployment writes its own")
    bicep = quality_tool_single_file(ctx.attr.bicep, "bicep")

    return deploy_config(
        ctx,
        "bicep_registry",
        {
            "bicep_rloc": rlocation_path(ctx, bicep),
            "file_rlocs": [rlocation_path(ctx, f) for f in files],
            "module_rloc": rlocation_path(ctx, module),
            "registry": ctx.attr.registry,
            "repository": ctx.attr.repository,
            "version": ctx.attr.version,
        },
        ctx.runfiles(files = files + [bicep]),
    )

_bicep_registry_config = rule(
    implementation = _bicep_registry_config_impl,
    doc = "Writes the deploy config for one Bicep registry deployment.",
    attrs = {
        "bicep": attr.label(
            doc = "The dx_quality_tool naming the pinned bicep executable.",
            mandatory = True,
        ),
        "deps": attr.label_list(doc = "bicep_library targets and files the module refers to.", allow_files = True),
        "module": attr.label(
            doc = "The .bicep file to publish.",
            allow_single_file = [".bicep"],
            mandatory = True,
        ),
        "registry": attr.string(doc = "Registry host.", mandatory = True),
        "repository": attr.string(doc = "Module path in the registry.", mandatory = True),
        "version": attr.string(doc = "Tag the module is published under.", mandatory = True),
    },
)

def bicep_registry_deploy(name, module, registry, version, deps = [], package = "", build_mode = "release", sbom = None, size_budget = None, tags = None, visibility = None, testonly = False, target_compatible_with = None):
    """Publishes one Bicep module as a local-first Bicep registry deployment."""
    attrs = deploy_attrs(tags, visibility, testonly, target_compatible_with)
    pkg, _ = deploy_identity(name, package, "", bicep_registry_repository_error, bicep_registry_version_error)
    where = " (in " + native.package_name() + ":" + name + ")"
    for error in [bicep_registry_host_error(registry), bicep_registry_version_error(version)]:
        if error != "":
            fail(error + where)

    _bicep_registry_config(
        name = name + "_config",
        bicep = str(Label("//config:tool_bicep")),
        deps = deps,
        module = module,
        registry = registry,
        repository = pkg,
        version = version,
        **attrs,
    )

    tool_deployment(name, [module], build_mode, sbom, size_budget, attrs)
