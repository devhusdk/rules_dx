"""The @dx_platforms repository, which holds the platform name of the host."""

load(":names.bzl", "host_error", "host_name")

visibility(["//platforms/..."])

def _hub_impl(rctx):
    error = host_error(rctx.os.name, rctx.os.arch)
    if error:
        fail(error)
    host = host_name(rctx.os.name, rctx.os.arch)
    rctx.file("BUILD.bazel", 'exports_files(["host.bzl"])\n')
    rctx.file("host.bzl", '"""The platform name of the host this repository was written on."""\n\nHOST = {}\n'.format(json.encode(host)))
    return rctx.repo_metadata(reproducible = False)

platforms_hub = repository_rule(
    implementation = _hub_impl,
    doc = "Writes the platform name of the host.",
)
