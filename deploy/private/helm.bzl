"""Local-first Helm chart publisher for dx deploy."""

load("//core:rlocation.bzl", "rlocation_path")
load("//core/quality:quality_tool.bzl", "quality_tool_single_file")
load("//helm/private:providers.bzl", "HelmChartInfo")
load(":config.bzl", "DEPLOY_TOOL", "deploy_attrs", "deploy_config", "deployment_budget")
load(":deployment.bzl", "deployment")
load(":validate_helm.bzl", "helm_version_error")
load(":validate_oci.bzl", "oci_registry_error", "oci_repository_error")

visibility(["//deploy/tests/fixtures/helm_chart"])

def _helm_config_impl(ctx):
    """Writes the deploy config for one Helm chart deployment."""
    info = ctx.attr.chart[HelmChartInfo]
    label = ctx.attr.chart.label
    prefix = (label.repo_name or ctx.workspace_name) + "/" + (label.package + "/" if label.package else "")
    files = []
    for f in ctx.attr.chart[DefaultInfo].files.to_list():
        rloc = rlocation_path(ctx, f)
        if not rloc.startswith(prefix):
            fail("helm_chart_deploy " + str(ctx.label) + ": chart file " + rloc + " is outside " + prefix)
        files.append({"path": rloc[len(prefix):], "rloc": rloc})
    if "Chart.yaml" not in [f["path"] for f in files]:
        fail("helm_chart_deploy " + str(ctx.label) + ": chart " + str(label) + " has no Chart.yaml")
    helm = quality_tool_single_file(ctx.attr.helm, "helm")
    return deploy_config(
        ctx,
        "helm_chart",
        {
            "deploy_name": ctx.attr.deploy_name,
            "files": files,
            "helm_rloc": rlocation_path(ctx, helm),
            "registry": ctx.attr.registry,
            "repository": ctx.attr.repository,
            "version": ctx.attr.version,
        },
        ctx.runfiles(files = [helm] + ctx.attr.chart[DefaultInfo].files.to_list() + info.subcharts),
    )

_helm_config = rule(
    implementation = _helm_config_impl,
    doc = "Writes the deploy config for one Helm chart deployment.",
    attrs = {
        "chart": attr.label(
            doc = "The helm_library to package and push.",
            mandatory = True,
            providers = [HelmChartInfo],
        ),
        "deploy_name": attr.string(doc = "Deploy target name.", mandatory = True),
        "helm": attr.label(
            doc = "The dx_quality_tool naming the pinned helm executable.",
            mandatory = True,
        ),
        "registry": attr.string(doc = "OCI registry host plus optional path.", mandatory = True),
        "repository": attr.string(doc = "Path under the registry, empty for none.", mandatory = True),
        "version": attr.string(doc = "Release version Chart.yaml must declare, empty to publish Chart.yaml's version."),
    },
)

def helm_chart_deploy(name, chart, registry, version = "", repository = "", build_mode = "release", sbom = None, size_budget = None, tags = None, visibility = None, testonly = False, target_compatible_with = None):
    """Packages a helm_library and pushes it to an OCI registry as a local-first deployment."""
    attrs = deploy_attrs(tags, visibility, testonly, target_compatible_with)
    where = " (in " + native.package_name() + ":" + name + ")"
    if version != "":
        version_error = helm_version_error(version)
        if version_error != "":
            fail(version_error + where)
    registry_error = oci_registry_error(registry)
    if registry_error != "":
        fail(registry_error.replace("oci_deploy", "helm_chart_deploy") + where)
    if repository != "":
        repository_error = oci_repository_error(repository)
        if repository_error != "":
            fail(repository_error.replace("oci_deploy", "helm_chart_deploy") + where)

    config_target = name + "_config"
    _helm_config(
        name = config_target,
        chart = chart,
        deploy_name = name,
        helm = str(Label("//config:tool_helm")),
        registry = registry,
        repository = repository,
        version = version,
        **attrs
    )

    deployment(
        name = name,
        sbom = sbom,
        config = ":" + config_target,
        deploy = DEPLOY_TOOL,
        build_mode = build_mode,
        **(deployment_budget(name, size_budget, [chart]) | attrs)
    )
