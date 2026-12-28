"""Hermetic npm pack feed publisher for dx deploy."""

load("@bazel_lib//lib:run_binary.bzl", "run_binary")
load("//core:rlocation.bzl", "rlocation_path")
load(":api_compat.bzl", "API_COMPAT_ATTRS", "api_compat_error")
load(":config.bzl", "deploy_attrs", "deploy_config", "deploy_identity")
load(":deployment.bzl", "tool_deployment")
load(":validate.bzl", "run_binary_arg")
load(":validate_npm.bzl", "npm_access_error", "npm_package_error", "npm_provenance_error", "npm_registry_url_error", "npm_tag_error")

visibility("private")

_DX = Label("@dx_prebuilt//dx:npm_packer")

def npm_effective_provenance(access, provenance):
    """Resolves the default provenance policy for an access mode."""
    if provenance == "":
        return "required" if access == "public" else "none"
    return provenance

def npm_filenames(name):
    """Returns the deterministic (tarball, feed) output names."""
    return (name + ".tgz", name + ".feed.json")

_NODE_TOOLCHAIN = "@rules_nodejs//nodejs:toolchain_type"

def _npm_config_impl(ctx):
    """Writes the deploy config for one npm deployment."""
    nodeinfo = ctx.toolchains[_NODE_TOOLCHAIN].nodeinfo
    npm_cli = [f for f in nodeinfo.npm_sources.to_list() if f.path.endswith("node_modules/npm/bin/npm-cli.js")]
    if len(npm_cli) != 1:
        fail("npm_deploy " + str(ctx.label) + ": the node toolchain provides " + str(len(npm_cli)) + " npm-cli.js files, want exactly one")
    return deploy_config(
        ctx,
        "npm",
        {
            "api_baseline": ctx.attr.api_baseline,
            "api_compat": ctx.attr.api_compat,
            "api_extractor_rloc": rlocation_path(ctx, ctx.executable._api_extractor),
            "feed_rloc": rlocation_path(ctx, ctx.file.feed),
            "node_rloc": rlocation_path(ctx, nodeinfo.node),
            "npm_cli_rloc": rlocation_path(ctx, npm_cli[0]),
            "tarball_rloc": rlocation_path(ctx, ctx.file.tarball),
        },
        ctx.runfiles(files = [ctx.file.feed, ctx.file.tarball, nodeinfo.node], transitive_files = nodeinfo.npm_sources).merge(ctx.attr._api_extractor[DefaultInfo].default_runfiles),
    )

_npm_config = rule(
    implementation = _npm_config_impl,
    doc = "Writes the deploy config for one npm deployment.",
    toolchains = [_NODE_TOOLCHAIN],
    attrs = API_COMPAT_ATTRS | {
        "_api_extractor": attr.label(
            default = Label("//javascript/private/quality/bin:api_extractor"),
            executable = True,
            cfg = "exec",
        ),
        "feed": attr.label(allow_single_file = True, mandatory = True, doc = "Packed feed JSON."),
        "tarball": attr.label(allow_single_file = True, mandatory = True, doc = "Packed tarball."),
    },
)

def npm_deploy(name, package = "", dist_tag = "latest", srcs = None, registry_url = "https://registry.npmjs.org", access = "public", provenance = "", build_mode = "release", sbom = None, api_compat = "fail", api_baseline = None, size_budget = None, tags = None, visibility = None, testonly = False, target_compatible_with = None):
    """Packs files into a local npm feed with public or restricted access and a provenance policy."""
    attrs = deploy_attrs(tags, visibility, testonly, target_compatible_with)
    package, _ = deploy_identity(name, package, "", npm_package_error, npm_package_error)
    tag_error = npm_tag_error(dist_tag)
    if tag_error != "":
        fail(tag_error + " (in " + native.package_name() + ":" + name + ")")
    registry_url_error = npm_registry_url_error(registry_url)
    if registry_url_error != "":
        fail(registry_url_error + " (in " + native.package_name() + ":" + name + ")")
    access_error = npm_access_error(package, access)
    if access_error != "":
        fail(access_error + " (in " + native.package_name() + ":" + name + ")")
    provenance = npm_effective_provenance(access, provenance)
    provenance_error = npm_provenance_error(access, registry_url, provenance)
    if provenance_error != "":
        fail(provenance_error + " (in " + native.package_name() + ":" + name + ")")
    if not srcs:
        fail("npm_deploy " + native.package_name() + ":" + name +
             ": need at least one src")

    api_error = api_compat_error("npm_deploy", api_compat, api_baseline)
    if api_error != "":
        fail(api_error + " (in " + native.package_name() + ":" + name + ")")
    (tarball, feed) = npm_filenames(name)
    pack_target = name + "_pack"

    run_binary(
        name = pack_target,
        srcs = srcs,
        outs = [tarball, feed],
        args = [
            "npm_packer",
            run_binary_arg(package),
            run_binary_arg(dist_tag),
            run_binary_arg(registry_url),
            run_binary_arg(access),
            run_binary_arg(provenance),
            "$(execpath " + tarball + ")",
            "$(execpath " + feed + ")",
        ] + ["$(execpaths " + str(src) + ")" for src in srcs],
        tool = _DX,
        **attrs,
    )

    _npm_config(
        name = name + "_config",
        feed = ":" + feed,
        tarball = ":" + tarball,
        api_compat = api_compat,
        api_baseline = api_baseline,
        **attrs,
    )

    tool_deployment(name, [":" + tarball], build_mode, sbom, size_budget, attrs)
