"""Repository rules that stand in for CUDA until the EULA is accepted."""

visibility(["//cuda"])

def _cuda_unaccepted_impl(repository_ctx):
    if repository_ctx.attr.error:
        fail(repository_ctx.attr.error)
    return repository_ctx.repo_metadata(reproducible = True)

cuda_unaccepted = repository_rule(
    implementation = _cuda_unaccepted_impl,
    attrs = {
        "error": attr.string(mandatory = True, doc = "Message the fetch fails with."),
    },
    doc = "Fails every fetch with the unaccepted-license message.",
)

def _cuda_license_state_impl(repository_ctx):
    repository_ctx.file("BUILD.bazel", "exports_files([\"accepted.bzl\"])\n")
    repository_ctx.file("accepted.bzl", "ACCEPTED = {}\n".format(repository_ctx.attr.accepted))
    return repository_ctx.repo_metadata(reproducible = True)

cuda_license_state = repository_rule(
    implementation = _cuda_license_state_impl,
    attrs = {
        "accepted": attr.bool(mandatory = True, doc = "Whether the root module accepts the CUDA Toolkit EULA."),
    },
    doc = "Records whether the CUDA Toolkit EULA is accepted, so CUDA targets can be marked incompatible.",
)
