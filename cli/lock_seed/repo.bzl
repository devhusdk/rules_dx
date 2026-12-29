"""The @dx_root_lock repository, which holds the module lock without loading the root package."""

visibility("private")

def _dx_root_lock_impl(rctx):
    rctx.file("MODULE.bazel.lock", rctx.read(rctx.attr.lock), legacy_utf8 = False)
    rctx.file("BUILD.bazel", "exports_files([\"MODULE.bazel.lock\"])\n")
    return rctx.repo_metadata(reproducible = True)

dx_root_lock = repository_rule(
    implementation = _dx_root_lock_impl,
    attrs = {"lock": attr.label(allow_single_file = True, mandatory = True, doc = "The lock to expose.")},
    doc = "Exposes a module lock as a file of its own repository.",
)
