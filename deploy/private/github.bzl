"""Draft-only GitHub Release publisher for dx deploy."""

load("//core:rlocation.bzl", "rlocation_path")
load("//deploy/private/release:signing.bzl", "SIGNING_COSIGN_VERSION")
load("//deploy/private/release/cosign:cosign.bzl", "CosignInfo")
load(":config.bzl", "DxRegistryArtifactsInfo", "deploy_attrs", "deploy_config")
load(":deployment.bzl", "tool_deployment")
load(":sbom.bzl", "deploy_sbom")
load(":validate_github.bzl", "github_asset_collision_error", "github_notes_error", "github_tag_error")

visibility(["//deploy/private/sbom_demo", "//deploy/tests/runfiles"])

def _github_config_impl(ctx):
    """Writes the deploy config for one draft release."""
    asset_rlocs = []
    asset_files = []
    runfiles = ctx.runfiles()
    asset_names = []
    for target in ctx.attr.artifacts:
        info = target[DefaultInfo]
        f = info.files_to_run.executable
        if f == None:
            files = info.files.to_list()
            if len(files) != 1:
                fail("github_deploy " + str(ctx.label) + ": artifact " +
                     str(target.label) + " provides " +
                     str(len(files)) + " files, want exactly one " +
                     "(executables resolve to their binary)")
            f = files[0]
        asset_rlocs.append(rlocation_path(ctx, f))
        asset_files.append(f)
        runfiles = runfiles.merge(info.default_runfiles)
        asset_names.append((str(target.label), f.basename))

    attestations = []
    registry_files = []
    for target in ctx.attr.registry_deploys:
        info = target[DxRegistryArtifactsInfo]
        rlocs = [rlocation_path(ctx, f) for f in info.files]
        registry_files.extend(info.files)
        attestations.append({
            "attach": ctx.attr.attach and info.registry == "crates",
            "crate_name": info.crate_name,
            "registry": info.registry,
            "rlocs": rlocs,
            "version": info.version,
        })
        if ctx.attr.attach and info.registry == "maven":
            asset_rlocs.extend(rlocs)
            asset_files.extend(info.files)
            asset_names.extend([(str(target.label), f.basename) for f in info.files])

    collision_error = github_asset_collision_error(asset_names)
    if collision_error != "":
        fail("github_deploy " + str(ctx.label) + ": " + collision_error)

    cosign_rloc = ""
    cosign_sha256 = ""
    cosign_runfiles = ctx.runfiles()
    cosign_files = []
    if ctx.attr.sign != "off":
        cosign = ctx.attr.cosign[CosignInfo]
        cosign_rloc = rlocation_path(ctx, cosign.file)
        cosign_sha256 = cosign.sha256
        cosign_files = [cosign.file]
        cosign_runfiles = ctx.attr.cosign[DefaultInfo].default_runfiles

    return deploy_config(
        ctx,
        "github",
        {
            "gh_rloc": rlocation_path(ctx, ctx.file.gh),
            "sign": ctx.attr.sign,
            "cosign_rloc": cosign_rloc,
            "cosign_sha256": cosign_sha256,
            "cosign_version": SIGNING_COSIGN_VERSION if cosign_rloc else "",
            "asset_rlocs": asset_rlocs,
            "attestations": attestations,
            "deploy_name": ctx.attr.deploy_name,
            "tag": "current" if ctx.attr.tag_from_head else ctx.attr.release_tag,
            "notes": "file" if ctx.file.notes_file else ctx.attr.notes,
            "notes_rloc": rlocation_path(ctx, ctx.file.notes_file) if ctx.file.notes_file else "",
            "notes_diff": ctx.attr.notes_diff,
        },
        ctx.runfiles(files = asset_files + registry_files + cosign_files + [ctx.file.gh] + ctx.files.gh_files + ([ctx.file.notes_file] if ctx.file.notes_file else [])).merge(runfiles).merge(cosign_runfiles),
    )

_github_config = rule(
    doc = "Writes the deploy config for one draft release.",
    implementation = _github_config_impl,
    attrs = {
        "gh": attr.label(
            default = Label("//deploy/private/pins:gh"),
            allow_single_file = True,
            cfg = "exec",
            doc = "Pinned gh executable.",
        ),
        "gh_files": attr.label(
            default = Label("//deploy/private/pins:gh_files"),
            allow_files = True,
            cfg = "exec",
            doc = "Files the pinned gh needs at run time.",
        ),
        "cosign": attr.label(
            doc = "The pinned cosign binary; set when sign is not off.",
            cfg = "exec",
            providers = [CosignInfo],
        ),
        "sign": attr.string(mandatory = True, doc = "'auto', 'off' or 'required'."),
        "artifacts": attr.label_list(mandatory = True, doc = "Files to attach as release assets."),
        "registry_deploys": attr.label_list(
            doc = "crates_deploy and maven_deploy targets whose artifacts get a gh attestation verify line in the release body.",
            providers = [DxRegistryArtifactsInfo],
        ),
        "attach": attr.bool(doc = "Also upload the maven_deploy files of registry_deploys, and the crates_deploy .crate that crates.io serves, as release assets."),
        "deploy_name": attr.string(mandatory = True, doc = "Deploy target name."),
        "release_tag": attr.string(doc = "Release tag. Empty when tag_from_head is set."),
        "tag_from_head": attr.bool(doc = "Use the tag that points at HEAD."),
        "notes": attr.string(default = "commits", doc = "'commits' or 'none'."),
        "notes_file": attr.label(allow_single_file = True, doc = "Markdown file used as the release body."),
        "notes_diff": attr.string_list(doc = "Workspace paths whose git diff since the previous tag ends the commit notes."),
    },
)

def github_deploy(name, artifacts, release_tag = "", tag_from_head = False, build_mode = "release", sbom = None, notes = "commits", notes_file = None, notes_diff = [], sign = "auto", registry_deploys = [], attach = True, size_budget = None, tags = None, visibility = None, testonly = False, target_compatible_with = None):
    """Publishes pinned files as a draft-only GitHub Release."""
    attrs = deploy_attrs(tags, visibility, testonly, target_compatible_with)
    if tag_from_head:
        if release_tag != "":
            fail("github_deploy: release_tag and tag_from_head are exclusive (in " + native.package_name() + ":" + name + ")")
    else:
        release_tag = release_tag or "v0.0.0-dryrun"
        tag_error = github_tag_error(release_tag)
        if tag_error != "":
            fail(tag_error + " (in " + native.package_name() + ":" + name + ")")
    notes_error = github_notes_error(notes, notes_file, notes_diff)
    if notes_error != "":
        fail(notes_error + " (in " + native.package_name() + ":" + name + ")")
    if notes_file:
        notes = "none"

    if sign not in ["auto", "off", "required"]:
        fail("github_deploy: sign must be 'auto', 'off' or 'required', got '" + sign + "' (in " + native.package_name() + ":" + name + ")")

    bom = deploy_sbom(name, artifacts, tags)
    _github_config(
        name = name + "_config",
        artifacts = artifacts + ([bom] if bom else []),
        attach = attach,
        registry_deploys = registry_deploys,
        cosign = Label("//deploy/private/release/cosign") if sign != "off" else None,
        sign = sign,
        deploy_name = name,
        notes = notes,
        notes_file = notes_file,
        notes_diff = notes_diff,
        release_tag = release_tag,
        tag_from_head = tag_from_head,
        **attrs,
    )

    tool_deployment(name, artifacts, build_mode, sbom, size_budget, attrs)
