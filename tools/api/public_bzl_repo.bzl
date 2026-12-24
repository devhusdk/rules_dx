"""The @dx_public_bzl repository, which lists the .bzl files that are public API."""

visibility("private")

_PUBLIC_NAMES = [
    "defs.bzl",
    "extensions.bzl",
    "grpc.bzl",
    "proto.bzl",
    "repositories.bzl",
    "wasm_bindgen.bzl",
]

def _public_bzl_repo_impl(rctx):
    candidates = {
        "//{}:{}".format(directory.basename, name): directory.get_child(name)
        for directory in rctx.path(Label("//:MODULE.bazel")).dirname.readdir(watch = "yes")
        if not directory.basename.startswith((".", "bazel-")) and directory.is_dir
        for name in _PUBLIC_NAMES
    }
    rctx.watch(*candidates.values())
    labels = sorted([label for label, path in candidates.items() if path.exists])
    rctx.file("BUILD.bazel", "", executable = False)
    rctx.file("public_bzl.bzl", "PUBLIC_BZL = {}\n".format(json.encode_indent(labels)), executable = False)
    return rctx.repo_metadata(reproducible = True)

public_bzl_repo = repository_rule(
    implementation = _public_bzl_repo_impl,
    doc = "Writes public_bzl.bzl with PUBLIC_BZL, the labels of the public .bzl files of the top-level packages.",
)
