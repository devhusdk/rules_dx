"""Local-first Maven Central publisher for dx deploy."""

load("//core:rlocation.bzl", "rlocation_path")
load(":config.bzl", "DxRegistryArtifactsInfo", "deploy_attrs", "deploy_config", "deploy_identity")
load(":deployment.bzl", "tool_deployment")
load(":validate_maven.bzl", "maven_artifact_error", "maven_group_error", "maven_jar_error", "maven_javadoc_error", "maven_pom_error", "maven_sources_error", "maven_version_error")

visibility("private")

def _maven_config_impl(ctx):
    """Writes the deploy config for one Maven deployment."""
    jar_files = ctx.attr.jar[DefaultInfo].files.to_list()
    if len(jar_files) != 1:
        fail("maven_deploy " + str(ctx.label) + ": jar " +
             str(ctx.attr.jar.label) + " provides " +
             str(len(jar_files)) + " files, want exactly one .jar")
    jar_file = jar_files[0]
    jar_error = maven_jar_error(jar_file.basename)
    if jar_error != "":
        fail(jar_error + " (in " + str(ctx.label) + ")")

    pom_files = ctx.attr.pom[DefaultInfo].files.to_list()
    if len(pom_files) != 1:
        fail("maven_deploy " + str(ctx.label) + ": pom " +
             str(ctx.attr.pom.label) + " provides " +
             str(len(pom_files)) + " files, want exactly one .pom")
    pom_file = pom_files[0]
    pom_error = maven_pom_error(pom_file.basename)
    if pom_error != "":
        fail(pom_error + " (in " + str(ctx.label) + ")")

    values = {
        "artifact": ctx.attr.artifact,
        "group": ctx.attr.group,
        "jar_rloc": rlocation_path(ctx, jar_file),
        "pom_rloc": rlocation_path(ctx, pom_file),
        "version": ctx.attr.version,
    }
    pinned = [jar_file, pom_file]
    seen = {jar_file.path: "jar"}
    for kind, attr_value, check in [
        ("sources", ctx.attr.sources, maven_sources_error),
        ("javadoc", ctx.attr.javadoc, maven_javadoc_error),
    ]:
        if attr_value == None:
            continue
        files = attr_value[DefaultInfo].files.to_list()
        if len(files) != 1:
            fail("maven_deploy " + str(ctx.label) + ": " + kind + " " +
                 str(attr_value.label) + " provides " + str(len(files)) +
                 " files, want exactly one .jar")
        extra = files[0]
        extra_error = check(extra.basename)
        if extra_error != "":
            fail(extra_error + " (in " + str(ctx.label) + ")")
        if extra.path in seen:
            fail("maven_deploy " + str(ctx.label) + ": " + kind +
                 " is the same file as " + seen[extra.path])
        seen[extra.path] = kind
        values[kind + "_rloc"] = rlocation_path(ctx, extra)
        pinned.append(extra)

    return deploy_config(ctx, "maven", values, ctx.runfiles(files = pinned)) + [DxRegistryArtifactsInfo(
        registry = "maven",
        files = pinned,
        crate_name = "",
        version = "",
    )]

_maven_config = rule(
    implementation = _maven_config_impl,
    doc = "Writes the deploy config for one Maven deployment.",
    attrs = {
        "artifact": attr.string(
            doc = "Maven artifact id the jar and pom are published under.",
            mandatory = True,
        ),
        "group": attr.string(
            doc = "Maven group id the jar and pom are published under.",
            mandatory = True,
        ),
        "jar": attr.label(
            doc = "Single jar file to publish.",
            allow_single_file = True,
            mandatory = True,
        ),
        "javadoc": attr.label(
            doc = "Optional javadoc jar published as -javadoc.jar.",
            allow_single_file = True,
        ),
        "pom": attr.label(
            doc = "Single pom file published alongside the jar.",
            allow_single_file = True,
            mandatory = True,
        ),
        "sources": attr.label(
            doc = "Optional sources jar published as -sources.jar.",
            allow_single_file = True,
        ),
        "version": attr.string(
            doc = "Version the pom must declare, empty to publish the pom's version.",
        ),
    },
)

def maven_deploy(name, jar, pom, group, artifact = "", version = "", build_mode = "release", sources = None, javadoc = None, sbom = None, size_budget = None, tags = None, visibility = None, testonly = False, target_compatible_with = None):
    """Publishes one jar and its pom as a Maven deployment."""
    attrs = deploy_attrs(tags, visibility, testonly, target_compatible_with)
    group_error = maven_group_error(group)
    if group_error != "":
        fail(group_error + " (in " + native.package_name() + ":" + name + ")")
    artifact, version = deploy_identity(name, artifact, version, maven_artifact_error, maven_version_error)

    _maven_config(
        name = name + "_config",
        artifact = artifact,
        group = group,
        jar = jar,
        javadoc = javadoc,
        pom = pom,
        sources = sources,
        version = version,
        **attrs,
    )

    tool_deployment(name, [jar, pom] + ([sources] if sources else []) + ([javadoc] if javadoc else []), build_mode, sbom, size_budget, attrs)
