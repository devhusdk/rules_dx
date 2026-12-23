"""The @dx_module_file repository, which holds a copy of MODULE.bazel."""

visibility("private")

def _module_file_repo_impl(rctx):
    rctx.file("module_file.txt", rctx.read(rctx.attr.module_file), executable = False)
    rctx.file("BUILD.bazel", "exports_files([\"module_file.txt\"])\n", executable = False)
    return rctx.repo_metadata(reproducible = True)

module_file_repo = repository_rule(
    implementation = _module_file_repo_impl,
    attrs = {"module_file": attr.label(doc = "The MODULE.bazel to copy.", mandatory = True)},
    doc = "Copies a MODULE.bazel, so that a target can read it without the package it is in.",
)
