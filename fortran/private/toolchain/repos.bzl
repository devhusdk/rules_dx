"""Hermetic flang-rt source acquisition."""

load("//core:fetch.bzl", "fetch_pinned")

visibility("private")

HUB_NAME = "dx_fortran_toolchains"

FLANG_RT_NAME = "dx_fortran_flang_rt"

_TREES = [
    "flang-rt",
    "flang/include/flang",
    "flang/lib/Decimal",
    "libc/shared",
]

def flang_rt_build(template, hub):
    """Returns the flang-rt BUILD file wired to the hub's exec Flang."""
    return template.replace("{flang}", "@" + hub + "//:flang")

def _flang_rt_impl(rctx):
    source = "_src/llvm-project.tar.zst"
    fetch_pinned(rctx, urls = rctx.attr.urls, sha256 = rctx.attr.sha256, download_as = source)
    for tree in _TREES:
        rctx.extract(source, output = tree, strip_prefix = rctx.attr.strip_prefix + "/" + tree)
    rctx.delete("_src")
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", flang_rt_build(rctx.read(rctx.attr.build_file), HUB_NAME))
    return rctx.repo_metadata(reproducible = True)

flang_rt_repo = repository_rule(
    implementation = _flang_rt_impl,
    doc = "Extracts flang-rt and the Flang and libc headers it includes from the pinned LLVM sources.",
    attrs = {
        "build_file": attr.label(mandatory = True, doc = "BUILD file for the flang-rt sources."),
        "sha256": attr.string(mandatory = True, doc = "Digest of the LLVM source archive."),
        "strip_prefix": attr.string(mandatory = True, doc = "Top directory of the LLVM source archive."),
        "urls": attr.string_list(mandatory = True, doc = "URLs of the LLVM source archive."),
    },
)
