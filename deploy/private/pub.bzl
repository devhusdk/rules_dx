"""Local-first pub.dev publisher for dx deploy."""

load("@dx_langs//:langs.bzl", "LOCK_REGISTRY")
load("//core:rlocation.bzl", "rlocation_path")
load(":config.bzl", "deploy_attrs", "deploy_config", "deploy_identity")
load(":deployment.bzl", "tool_deployment")
load(":validate_pub.bzl", "PUB_DEFAULT_REGISTRY_URL", "pub_name_error", "pub_registry_url_error", "pub_version_error")

visibility(["//deploy/tests/fixtures/pub_package"])

_MANIFEST = LOCK_REGISTRY["pub"]["manifest"]

def _pub_config_impl(ctx):
    """Writes the deploy config for one pub.dev deployment."""
    package_files = ctx.files.srcs
    if len(package_files) == 0:
        fail("pub_deploy " + str(ctx.label) + ": srcs provide no files, want at least " + _MANIFEST)
    rlocs = [rlocation_path(ctx, f) for f in package_files]
    values = {
        "registry_url": ctx.attr.registry_url,
        "package_name": ctx.attr.package_name,
        "package_rlocs": rlocs,
        "version": ctx.attr.version,
    }
    runfiles = ctx.runfiles(files = package_files).merge_all([src[DefaultInfo].default_runfiles for src in ctx.attr.srcs])
    return deploy_config(ctx, "pub", values, runfiles)

_pub_config = rule(
    implementation = _pub_config_impl,
    doc = "Writes the deploy config for one pub.dev deployment.",
    attrs = {
        "registry_url": attr.string(
            doc = "HTTPS URL of the pub server.",
            mandatory = True,
        ),
        "srcs": attr.label_list(
            doc = "Package targets whose files are published by the deployment.",
            allow_files = True,
            mandatory = True,
        ),
        "package_name": attr.string(
            doc = "Name the package is published under, taken from the deployment target name.",
            mandatory = True,
        ),
        "version": attr.string(
            doc = "Package version the manifest must declare, empty to publish the manifest's version.",
        ),
    },
)

def pub_deploy(name, srcs, package = "", version = "", registry_url = PUB_DEFAULT_REGISTRY_URL, build_mode = "release", sbom = None, size_budget = None, tags = None, visibility = None, testonly = False, target_compatible_with = None):
    """Publishes a Dart or Flutter package as a local-first pub.dev deployment."""
    attrs = deploy_attrs(tags, visibility, testonly, target_compatible_with)
    pkg, version = deploy_identity(name, package, version, pub_name_error, pub_version_error)
    registry_error = pub_registry_url_error(registry_url)
    if registry_error != "":
        fail(registry_error + " (in " + native.package_name() + ":" + name + ")")

    _pub_config(
        name = name + "_config",
        registry_url = registry_url,
        srcs = srcs,
        package_name = pkg,
        version = version,
        **attrs,
    )

    tool_deployment(name, srcs, build_mode, sbom, size_budget, attrs)
