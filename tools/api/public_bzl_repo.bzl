"""The @dx_public_bzl repository, which lists the .bzl files that are public API and those of the rules behind it."""

visibility("private")

_PUBLIC_NAMES = [
    "defs.bzl",
    "extensions.bzl",
    "grpc.bzl",
    "java.bzl",
    "proto.bzl",
    "rust.bzl",
    "wasm_bindgen.bzl",
]

_WRAPPED_NAME = "library.bzl"

def _existing(rctx, candidates):
    rctx.watch(*candidates.values())
    return sorted([label for label, path in candidates.items() if path.exists])

def _public_bzl_repo_impl(rctx):
    directories = [
        directory
        for directory in rctx.path(Label("//:MODULE.bazel")).dirname.readdir(watch = "yes")
        if not directory.basename.startswith((".", "bazel-")) and directory.is_dir
    ]
    public = _existing(rctx, {
        "//{}:{}".format(directory.basename, name): directory.get_child(name)
        for directory in directories
        for name in _PUBLIC_NAMES
    })
    wrapped = _existing(rctx, {
        "//{}/private:{}".format(directory.basename, _WRAPPED_NAME): directory.get_child("private", _WRAPPED_NAME)
        for directory in directories
    })
    rctx.file("BUILD.bazel", "", executable = False)
    rctx.file("public_bzl.bzl", "PUBLIC_BZL = {}\n\nWRAPPED_BZL = {}\n".format(json.encode_indent(public), json.encode_indent(wrapped)), executable = False)
    return rctx.repo_metadata(reproducible = True)

public_bzl_repo = repository_rule(
    implementation = _public_bzl_repo_impl,
    doc = "Writes public_bzl.bzl with PUBLIC_BZL, the labels of the public .bzl files of the top-level packages, and WRAPPED_BZL, those of the private rules that public macros of the same name wrap.",
)
