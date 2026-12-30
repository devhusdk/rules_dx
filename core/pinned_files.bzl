"""The cached repository rule that holds the pinned files of one pins.json, exported as they are."""

load(":fetch_files.bzl", "fetch_files")

visibility("//...")

_BUILD = """exports_files(glob(["**"], exclude = ["BUILD.bazel", "REPO.bazel"]), visibility = ["//visibility:public"])
"""

def _pinned_files_impl(rctx):
    fetch_files(rctx, [
        struct(canonical_id = " ".join(pin["urls"]), path = path, sha256 = pin["sha256"], urls = pin["urls"])
        for path, pin in json.decode(rctx.attr.files).items()
    ])
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", _BUILD)
    return rctx.repo_metadata(reproducible = True)

pinned_files = repository_rule(
    implementation = _pinned_files_impl,
    doc = "Downloads each file of an archives object to the path it is named by.",
    attrs = {"files": attr.string(mandatory = True, doc = "The archives object as JSON: path to sha256 and urls.")},
)
