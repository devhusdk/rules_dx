"""The cached repository rule that fetches one Terraform provider archive."""

load("//core:fetch.bzl", "fetch_pinned")
load("//core:netrc.bzl", "netrc_auth")
load("//core:package_metadata.bzl", "write_repo_metadata")

visibility(["//terraform/..."])

_PROVIDER_BUILD = """load("@rules_dx//terraform:defs.bzl", "terraform_provider")

terraform_provider(
    name = "provider",
    srcs = glob(["**/*"], exclude = ["BUILD.bazel", "WORKSPACE", "REPO.bazel", "MODULE.bazel"]),
    source = {source},
    target = {target},
    version = {version},
    visibility = ["//visibility:public"],
)
"""

def _repo_impl(ctx):
    fetch_pinned(
        ctx,
        urls = ctx.attr.urls,
        auth = netrc_auth(ctx, ctx.attr.urls),
        sha256 = ctx.attr.sha256,
        output = "%s/%s/%s" % (ctx.attr.source, ctx.attr.version, ctx.attr.target),
    )
    write_repo_metadata(ctx, "terraform", {"archives": [{"sha256": ctx.attr.sha256, "urls": ctx.attr.urls}], "name": ctx.attr.source, "version": ctx.attr.version})
    ctx.file("BUILD.bazel", _PROVIDER_BUILD.format(source = repr(ctx.attr.source), target = repr(ctx.attr.target), version = repr(ctx.attr.version)))
    return ctx.repo_metadata(reproducible = True)

provider_repo = repository_rule(
    implementation = _repo_impl,
    doc = "Fetches one Terraform provider archive for one platform.",
    attrs = {
        "sha256": attr.string(mandatory = True, doc = "SHA-256 of the provider archive."),
        "source": attr.string(mandatory = True, doc = "Provider source address, e.g. hashicorp/null."),
        "target": attr.string(mandatory = True, doc = "Terraform platform the archive is for, e.g. linux_amd64."),
        "urls": attr.string_list(mandatory = True, doc = "Download URLs of the provider archive."),
        "version": attr.string(mandatory = True, doc = "Provider version."),
    },
)
