"""Repository rule that assembles the Android SDK rules_android builds with."""

load("//core:fetch.bzl", "fetch_pinned")
load("//core:host.bzl", "host_cell")

visibility("private")

def _android_app_sdk_repo_impl(ctx):
    dirs = json.decode(ctx.attr.host_dirs.get(host_cell(ctx), "{}"))
    if len(dirs) == 0:
        ctx.template("BUILD.bazel", Label("@rules_android//rules/android_sdk_repository:empty.template.bzl"))
        return ctx.repo_metadata(reproducible = True)
    if ctx.attr.license_error != "":
        fail(ctx.attr.license_error)
    for dest, fields in dirs.items():
        fetch_pinned(
            ctx,
            urls = fields[0],
            sha256 = fields[1],
            canonical_id = fields[2],
            output = dest,
            strip_prefix = fields[3],
        )
    substitutions = dict(ctx.attr.substitutions)
    substitutions["__repository_name__"] = ctx.name
    ctx.template("BUILD.bazel", Label("@rules_android//rules/android_sdk_repository:template.bzl"), substitutions = substitutions)
    return ctx.repo_metadata(reproducible = True)

android_app_sdk_repo = repository_rule(
    implementation = _android_app_sdk_repo_impl,
    attrs = {
        "host_dirs": attr.string_dict(
            doc = "Host cell to a JSON map of directory under the SDK root to [url, sha256, canonical_id, strip_prefix].",
        ),
        "license_error": attr.string(doc = "Failure raised when the SDK is fetched without its license accepted."),
        "substitutions": attr.string_dict(doc = "Keys rules_android's SDK BUILD template takes."),
    },
)
