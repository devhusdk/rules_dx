"""Local-first Homebrew tap publisher for dx deploy."""

load("//core:rlocation.bzl", "rlocation_path")
load(":config.bzl", "DEPLOY_TOOL", "DxDeployConfigInfo", "deploy_attrs", "deploy_config")
load(":deployment.bzl", "deployment")
load(":validate_homebrew.bzl", "homebrew_formula_error", "homebrew_repo_error", "homebrew_text_error")

visibility("private")

def _homebrew_config_impl(ctx):
    """Writes the deploy config for one Homebrew tap deployment."""
    release = ctx.attr.release[DxDeployConfigInfo]
    if release.kind != "github":
        fail("homebrew_tap_deploy " + str(ctx.label) + ": release " +
             str(ctx.attr.release.label) + " is a " + release.kind +
             " deployment, want a github_deploy target")
    return deploy_config(
        ctx,
        "homebrew_tap",
        {
            "binary": ctx.attr.binary,
            "deploy_name": ctx.attr.deploy_name,
            "desc": ctx.attr.desc,
            "formula": ctx.attr.formula,
            "gh_rloc": rlocation_path(ctx, ctx.file.gh),
            "homepage": ctx.attr.homepage,
            "release_rloc": rlocation_path(ctx, release.file),
            "repo": ctx.attr.repo,
            "ruby_rloc": rlocation_path(ctx, ctx.file.ruby),
            "tap": ctx.attr.tap,
        },
        ctx.runfiles(files = [release.file, ctx.file.ruby, ctx.file.gh] + ctx.files.ruby_files + ctx.files.gh_files).merge(ctx.attr.release[DefaultInfo].default_runfiles),
    )

_homebrew_config = rule(
    implementation = _homebrew_config_impl,
    doc = "Writes the deploy config for one Homebrew tap deployment.",
    attrs = {
        "binary": attr.string(mandatory = True, doc = "Binary the archives hold, installed into bin."),
        "deploy_name": attr.string(mandatory = True, doc = "Deploy target name."),
        "desc": attr.string(mandatory = True, doc = "Formula description."),
        "formula": attr.string(mandatory = True, doc = "Formula name."),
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
        "homepage": attr.string(mandatory = True, doc = "Formula homepage URL."),
        "release": attr.label(
            mandatory = True,
            providers = [DxDeployConfigInfo],
            doc = "The github_deploy target whose archives the formula points at.",
        ),
        "repo": attr.string(mandatory = True, doc = "GitHub owner/repository that hosts the release."),
        "ruby": attr.label(
            default = Label("@ruby//:ruby_file"),
            allow_single_file = True,
            cfg = "exec",
            doc = "Pinned ruby that checks the formula syntax.",
        ),
        "ruby_files": attr.label(
            default = Label("@ruby//:files"),
            allow_files = True,
            cfg = "exec",
            doc = "Files the pinned ruby needs at run time.",
        ),
        "tap": attr.string(mandatory = True, doc = "GitHub owner/repository of the tap."),
    },
)

def homebrew_tap_deploy(
        name,
        release,
        repo,
        tap,
        formula = None,
        binary = None,
        desc = None,
        homepage = None,
        build_mode = "release",
        sbom = None,
        tags = None,
        visibility = None,
        testonly = False,
        target_compatible_with = None):
    """Renders a Homebrew formula from a github_deploy release and pushes it to a tap."""
    attrs = deploy_attrs(tags, visibility, testonly, target_compatible_with)
    formula = formula or name
    where = " (in " + native.package_name() + ":" + name + ")"
    for error in [
        homebrew_formula_error(formula),
        homebrew_repo_error("repo", repo),
        homebrew_repo_error("tap", tap),
        homebrew_text_error("desc", desc or formula),
        homebrew_text_error("homepage", homepage or "https://github.com/" + repo),
        homebrew_text_error("binary", binary or formula),
    ]:
        if error != "":
            fail(error + where)

    config_target = name + "_config"
    _homebrew_config(
        name = config_target,
        binary = binary or formula,
        deploy_name = name,
        desc = desc or formula,
        formula = formula,
        homepage = homepage or "https://github.com/" + repo,
        release = release,
        repo = repo,
        tap = tap,
        **attrs
    )

    deployment(
        name = name,
        sbom = sbom,
        config = ":" + config_target,
        deploy = DEPLOY_TOOL,
        build_mode = build_mode,
        **attrs
    )
