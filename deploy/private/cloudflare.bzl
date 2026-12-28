"""Explicit-apply Cloudflare Pages publisher for dx deploy."""

load("@bazel_lib//lib:run_binary.bzl", "run_binary")
load("//core:rlocation.bzl", "rlocation_path")
load(":config.bzl", "deploy_attrs", "deploy_config")
load(":deployment.bzl", "tool_deployment")
load(":validate.bzl", "run_binary_arg")
load(":validate_cloudflare.bzl", "cloudflare_pages_error")

visibility("private")

_DX = Label("@dx_prebuilt//dx:cloudflare_verify")

def cloudflare_pages_intent(branch, production_branch):
    """Returns 'production' or 'preview' for a branch."""
    return "production" if branch == production_branch else "preview"

def _cloudflare_config_impl(ctx):
    """Writes the deploy config for one Pages deployment."""
    site = ctx.attr.site[DefaultInfo].files.to_list() if ctx.attr.site else []
    if ctx.attr.site and (len(site) != 1 or not site[0].is_directory):
        fail("cloudflare_pages_deploy " + str(ctx.label) + ": site " +
             str(ctx.attr.site.label) + " must provide exactly one directory " +
             "(for example a javascript_web_bundle)")
    wrangler_info = ctx.attr.wrangler[DefaultInfo]
    wrangler = wrangler_info.files_to_run.executable
    if wrangler == None:
        fail("cloudflare_pages_deploy " + str(ctx.label) + ": wrangler " +
             str(ctx.attr.wrangler.label) + " has no executable")
    return deploy_config(
        ctx,
        "cloudflare_pages",
        {
            "account_id": ctx.attr.account_id,
            "branch": ctx.attr.branch,
            "deploy_name": ctx.attr.deploy_name,
            "production_branch": ctx.attr.production_branch,
            "project": ctx.attr.project,
            "site_rloc": rlocation_path(ctx, site[0]) if site else "",
            "wrangler_rloc": rlocation_path(ctx, wrangler),
        },
        ctx.runfiles(files = site + [wrangler]).merge(wrangler_info.default_runfiles),
    )

_cloudflare_config = rule(
    doc = "Writes the deploy config for one Pages deployment.",
    implementation = _cloudflare_config_impl,
    attrs = {
        "account_id": attr.string(mandatory = True, doc = "Cloudflare account id."),
        "branch": attr.string(mandatory = True, doc = "Branch to deploy."),
        "deploy_name": attr.string(mandatory = True, doc = "Deploy target name."),
        "production_branch": attr.string(mandatory = True, doc = "Project production branch."),
        "project": attr.string(mandatory = True, doc = "Pages project name."),
        "site": attr.label(allow_files = True, doc = "Static site directory. Without it, the run takes a folder."),
        "wrangler": attr.label(mandatory = True, cfg = "exec", executable = True, doc = "Pinned Wrangler executable."),
    },
)

def cloudflare_pages_deploy(name, account_id, project, branch, production_branch, site = None, wrangler = None, build_mode = "release", sbom = None, size_budget = None, tags = None, visibility = None, testonly = False, target_compatible_with = None):
    """Publishes a static site directory, or a folder given at run time, to an existing Cloudflare Pages project."""
    attrs = deploy_attrs(tags, visibility, testonly, target_compatible_with)
    wrangler = wrangler or str(Label("//javascript/private/quality/bin:wrangler"))
    error = cloudflare_pages_error(account_id, project, branch, production_branch)
    if error != "":
        fail(error + " (in " + native.package_name() + ":" + name + ")")

    check_target = name + "_check"

    if site:
        run_binary(
            name = check_target,
            srcs = [site],
            outs = [name + ".pages.json"],
            args = [
                "cloudflare_verify",
                run_binary_arg(account_id),
                run_binary_arg(project),
                run_binary_arg(branch),
                run_binary_arg(production_branch),
                "$(execpath " + site + ")",
                "$@",
            ],
            tool = _DX,
            **attrs,
        )

    _cloudflare_config(
        name = name + "_config",
        account_id = account_id,
        branch = branch,
        deploy_name = name,
        production_branch = production_branch,
        project = project,
        site = site,
        wrangler = wrangler,
        **attrs,
    )

    tool_deployment(
        name = name,
        data = [":" + check_target] if site else [],
        artifacts = [site] if site else [],
        attrs = attrs,
        build_mode = build_mode,
        sbom = sbom,
        size_budget = size_budget,
    )
