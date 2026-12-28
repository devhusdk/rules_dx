"""Local-first Ansible Galaxy publisher for dx deploy."""

load("//core:rlocation.bzl", "rlocation_path")
load("//core/quality:quality_tool.bzl", "quality_tool_binary")
load(":config.bzl", "deploy_attrs", "deploy_config", "deploy_identity")
load(":deployment.bzl", "tool_deployment")
load(":validate_ansible_galaxy.bzl", "ansible_galaxy_name_error", "ansible_galaxy_server_url_error", "ansible_galaxy_version_error")

visibility("private")

def _ansible_galaxy_config_impl(ctx):
    """Writes the deploy config for one Ansible Galaxy deployment."""
    collection_files = ctx.attr.collection[DefaultInfo].files.to_list()
    if "galaxy.yml" not in [f.basename for f in collection_files]:
        fail("ansible_galaxy_deploy " + str(ctx.label) + ": collection " +
             str(ctx.attr.collection.label) + " has no galaxy.yml, want the collection manifest")
    tool = quality_tool_binary(ctx.attr.galaxy, "ansible_lint")[DefaultInfo]
    galaxy = tool.files_to_run.executable
    if galaxy == None:
        fail("ansible_galaxy_deploy " + str(ctx.label) + ": --@rules_dx//config:tool_ansible_lint must be an executable target")
    runfiles = ctx.runfiles(files = collection_files + [galaxy]).merge_all([
        ctx.attr.collection[DefaultInfo].default_runfiles,
        tool.default_runfiles,
    ])

    return deploy_config(
        ctx,
        "ansible_galaxy",
        {
            "collection_name": ctx.attr.collection_name,
            "collection_rlocs": [rlocation_path(ctx, f) for f in collection_files],
            "galaxy_rloc": rlocation_path(ctx, galaxy),
            "server_url": ctx.attr.server_url,
            "version": ctx.attr.version,
        },
        runfiles,
    )

_ansible_galaxy_config = rule(
    implementation = _ansible_galaxy_config_impl,
    doc = "Writes the deploy config for one Ansible Galaxy deployment.",
    attrs = {
        "collection": attr.label(
            doc = "Target whose files (galaxy.yml and the collection sources) are published by the deployment.",
            allow_files = True,
            mandatory = True,
        ),
        "collection_name": attr.string(doc = "Collection name, as namespace.name.", mandatory = True),
        "galaxy": attr.label(
            doc = "The dx_quality_tool naming the pinned Python tool that carries ansible-galaxy.",
            mandatory = True,
        ),
        "server_url": attr.string(doc = "Galaxy server to publish to.", mandatory = True),
        "version": attr.string(
            doc = "Version galaxy.yml must declare, empty to publish galaxy.yml's version.",
        ),
    },
)

def ansible_galaxy_deploy(name, collection, package = "", version = "", server_url = "https://galaxy.ansible.com/", build_mode = "release", sbom = None, size_budget = None, tags = None, visibility = None, testonly = False, target_compatible_with = None):
    """Publishes a staged Ansible collection as a local-first Galaxy deployment."""
    attrs = deploy_attrs(tags, visibility, testonly, target_compatible_with)
    pkg, version = deploy_identity(name, package, version, ansible_galaxy_name_error, ansible_galaxy_version_error)
    error = ansible_galaxy_server_url_error(server_url)
    if error != "":
        fail(error + " (in " + native.package_name() + ":" + name + ")")

    _ansible_galaxy_config(
        name = name + "_config",
        collection = collection,
        collection_name = pkg,
        galaxy = str(Label("//config:tool_ansible_lint")),
        server_url = server_url,
        version = version,
        **attrs,
    )

    tool_deployment(name, [collection], build_mode, sbom, size_budget, attrs)
