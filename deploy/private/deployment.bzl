"""The deployment rule that dx deploy runs."""

load("//cli/launcher:defs.bzl", "DxLaunchInfo", "native_launch_descriptor_path")
load("//core:resources.bzl", "dx_check_resources")
load("//core:rlocation.bzl", "rlocation_path")
load("//core/testing:providers.bzl", "DxSubjectInfo", "display_label")
load(":config.bzl", "DEPLOY_TOOL", "DxDeployConfigInfo", "DxRegistryArtifactsInfo", "deployment_budget")
load(":sbom.bzl", "DxSbomFileInfo", "deploy_sbom", "dx_sbom")
load(":validate.bzl", "parse_size_budget", "size_budget_error")

visibility(["//deploy/private/release", "//deploy/private/sbom_demo"])

DeployInfo = provider(
    doc = "Deploy entrypoint identity and default build mode for dx deploy dispatch.",
    fields = {
        "app": "Label or None: the deployed app target when distinct from the deploy target.",
        "artifacts": "List of Labels: declared app artifact targets staged for the deploy tool.",
        "sbom": "String: exec path of the SPDX document, empty without an sbom.",
        "size_budget": "String: the size_budget attribute, empty when unset.",
        "size_stamp": "String: exec path of the file holding the checked size, empty without a budget.",
        "build_mode": "String: default build mode, one of 'debug', 'dev' or 'release'.",
    },
)

VALID_DEPLOY_BUILD_MODES = ["debug", "dev", "release"]

def _dx_deployment_impl(ctx):
    deploy_default = ctx.attr.deploy[DefaultInfo]
    run = deploy_default.files_to_run
    exe = run.executable if run != None else None
    if exe == None:
        fail("deployment " + str(ctx.label) + ": deploy target " +
             str(ctx.attr.deploy.label) + " has no executable")
    link = ctx.actions.declare_file(ctx.label.name + "/" + exe.basename)
    ctx.actions.symlink(output = link, target_file = exe, is_executable = True)
    runfiles = ctx.runfiles(files = [link]).merge(deploy_default.default_runfiles)
    if DxLaunchInfo in ctx.attr.deploy:
        descriptor = ctx.actions.declare_file(ctx.label.name + "/" + native_launch_descriptor_path(exe.basename))
        ctx.actions.symlink(output = descriptor, target_file = ctx.attr.deploy[DxLaunchInfo].descriptor)
        runfiles = runfiles.merge(ctx.runfiles(files = [descriptor]))
    budget_error = size_budget_error(ctx.attr.size_budget)
    if budget_error:
        fail("deployment " + str(ctx.label) + ": " + budget_error)
    if ctx.attr.size_budget and not ctx.attr.artifacts:
        fail("deployment " + str(ctx.label) + ": size_budget '" + ctx.attr.size_budget +
             "' has nothing to measure; list the files it bounds in artifacts")
    artifact_labels = []
    artifact_sets = []
    for target in ctx.attr.artifacts:
        info = target[DefaultInfo]
        if not info.files:
            fail("deployment " + str(ctx.label) + ": artifact " +
                 str(target.label) + " provides no files")
        artifact_labels.append(display_label(target.label))
        artifact_sets.append(info.files)
        runfiles = runfiles.merge(ctx.runfiles(transitive_files = info.files))
        runfiles = runfiles.merge(info.default_runfiles)
    artifact_files = depset(transitive = artifact_sets)
    for target in ctx.attr.data:
        runfiles = runfiles.merge(ctx.runfiles(transitive_files = target[DefaultInfo].files))
    extra = []
    environment = {}
    built = [link]
    if ctx.attr.config:
        config = ctx.attr.config[DxDeployConfigInfo]
        runfiles = runfiles.merge(ctx.attr.config[DefaultInfo].default_runfiles)
        runfiles = runfiles.merge(ctx.runfiles(files = [config.file]))
        extra.append(config)
        if DxRegistryArtifactsInfo in ctx.attr.config:
            extra.append(ctx.attr.config[DxRegistryArtifactsInfo])
        environment["DX_DEPLOY_CONFIG"] = rlocation_path(ctx, config.file)
    sbom_path = ""
    if ctx.attr.sbom:
        sbom_file = ctx.attr.sbom[DxSbomFileInfo].file
        runfiles = runfiles.merge(ctx.runfiles(files = [sbom_file]))
        environment["DX_DEPLOY_SBOM"] = rlocation_path(ctx, sbom_file)
        sbom_path = sbom_file.path
        built.append(sbom_file)
    app_label = None
    app_text = ""
    if ctx.attr.app:
        app_label = ctx.attr.app.label
        app_text = display_label(app_label)
    validation = []
    size_stamp = ""
    if ctx.attr.size_budget:
        stamp = ctx.actions.declare_file(ctx.label.name + ".size_budget")
        args = ctx.actions.args()
        args.add(parse_size_budget(ctx.attr.size_budget))
        args.add(stamp)
        args.add_all(artifact_files)
        ctx.actions.run(
            executable = ctx.executable._size_checker,
            arguments = ["size_checker", args],
            inputs = artifact_files,
            outputs = [stamp],
            mnemonic = "DxSizeBudget",
            resource_set = dx_check_resources,
            progress_message = "Checking size_budget of " + str(ctx.label),
        )
        validation.append(stamp)
        size_stamp = stamp.path
    if environment:
        extra.append(RunEnvironmentInfo(environment = environment))
    return [
        OutputGroupInfo(_validation = depset(validation)),
        DefaultInfo(
            executable = link,
            files = depset(built),
            runfiles = runfiles,
        ),
        DeployInfo(
            app = app_label,
            artifacts = [target.label for target in ctx.attr.artifacts],
            build_mode = ctx.attr.build_mode,
            sbom = sbom_path,
            size_budget = ctx.attr.size_budget,
            size_stamp = size_stamp,
        ),
        DxSubjectInfo(fields = {
            "app": app_text,
            "artifacts": ",".join(artifact_labels),
            "build_mode": ctx.attr.build_mode,
        }),
    ] + extra

deployment = rule(
    implementation = _dx_deployment_impl,
    doc = "Deployment that dx deploy runs with a declared build mode.",
    executable = True,
    attrs = {
        "app": attr.label(
            doc = "App target described by the deployment when distinct from the deploy target.",
            cfg = "target",
            executable = True,
            mandatory = False,
            providers = [DefaultInfo],
        ),
        "artifacts": attr.label_list(
            doc = "Artifact targets staged into the deployment runfiles.",
            allow_files = True,
            cfg = "target",
            mandatory = False,
        ),
        "config": attr.label(
            cfg = "target",
            mandatory = False,
            providers = [DxDeployConfigInfo],
            doc = "Deploy config the shared deploy_tool reads through DX_DEPLOY_CONFIG.",
        ),
        "data": attr.label_list(
            allow_files = True,
            cfg = "target",
            doc = "Extra target-config files built and shipped with the deployment.",
        ),
        "deploy": attr.label(
            doc = "Executable target that performs the deployment when run.",
            cfg = "exec",
            executable = True,
            mandatory = True,
        ),
        "sbom": attr.label(
            cfg = "target",
            mandatory = False,
            providers = [DxSbomFileInfo],
            doc = "SBOM staged with the deployment and counted by a dx deploy check.",
        ),
        "size_budget": attr.string(
            doc = "Largest total size of artifacts, such as 25MB (decimal B, KB, MB or GB). Empty means no budget.",
        ),
        "_size_checker": attr.label(
            cfg = "exec",
            default = Label("@dx_prebuilt//dx:size_checker"),
            executable = True,
        ),
        "build_mode": attr.string(
            doc = "Default build mode, one of debug, dev, or release.",
            default = "release",
            values = VALID_DEPLOY_BUILD_MODES,
        ),
    },
)

def tool_deployment(name, artifacts, build_mode, sbom, size_budget, attrs, **kwargs):
    """Declares the deployment that runs the shared deploy tool on the config target `<name>_config`, and its `<name>.sbom`."""
    dx_sbom(name, artifacts, attrs, options = sbom, visibility = attrs.get("visibility"))
    deployment(
        name = name,
        build_mode = build_mode,
        config = ":" + name + "_config",
        deploy = DEPLOY_TOOL,
        sbom = deploy_sbom(name, artifacts, attrs.get("tags")),
        **(deployment_budget(name, size_budget, artifacts) | attrs | kwargs),
    )
