"""Module extension that hands the pinned Bazel version to the dx_preset crate."""

visibility("private")

def _bazel_version_repo_impl(rctx):
    rctx.file("rustc_env", "DX_PRESET_BAZEL_VERSION={}\nDX_PRESET_BAZEL_PIN={}\n".format(rctx.attr.version, rctx.attr.pin))
    rctx.file("BUILD.bazel", 'exports_files(["rustc_env"], visibility = ["//visibility:public"])\n')
    return rctx.repo_metadata(reproducible = True)

bazel_version_repo = repository_rule(
    implementation = _bazel_version_repo_impl,
    attrs = {
        "pin": attr.string(mandatory = True),
        "version": attr.string(mandatory = True),
    },
)
