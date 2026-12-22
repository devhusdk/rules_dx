"""Hermetic flang-rt source acquisition."""

load("//core:fetch.bzl", "fetch_pin", "fetch_pinned")

visibility(["//fortran/tests"])

HUB_NAME = "dx_fortran_toolchains"

FLANG_RT_NAME = "dx_fortran_flang_rt"

_FLANG_TREES = [
    "include/flang",
    "lib/Decimal",
    "module",
]

def flang_major(version):
    """Returns the major version of one LLVM release."""
    return version.split(".")[0]

def flang_rt_build(template, hub):
    """Returns the flang-rt BUILD file wired to the hub's exec Flang."""
    return template.replace("{flang}", "@" + hub + "//:flang").replace("{compiler_files}", "@" + hub + "//:compiler_files")

def _flang_rt_impl(rctx):
    fetch_pin(rctx, rctx.attr, output = "flang-rt", strip_prefix = rctx.attr.strip_prefix + "/flang-rt")
    flang = "_src/flang.tar.xz"
    fetch_pinned(rctx, urls = rctx.attr.flang_urls, sha256 = rctx.attr.flang_sha256, download_as = flang)
    for tree in _FLANG_TREES:
        rctx.extract(flang, output = "flang/" + tree, strip_prefix = rctx.attr.flang_strip_prefix + "/" + tree)
    rctx.delete("_src")
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", flang_rt_build(rctx.read(rctx.attr.build_file), HUB_NAME))
    return rctx.repo_metadata(reproducible = True)

flang_rt_repo = repository_rule(
    implementation = _flang_rt_impl,
    doc = "Extracts the pinned flang-rt sources and their Flang headers.",
    attrs = {
        "build_file": attr.label(mandatory = True, doc = "BUILD file for the flang-rt sources."),
        "flang_sha256": attr.string(mandatory = True, doc = "Digest of the Flang source archive."),
        "flang_strip_prefix": attr.string(mandatory = True, doc = "Top directory of the Flang source archive."),
        "flang_urls": attr.string_list(mandatory = True, doc = "URLs of the Flang source archive."),
        "sha256": attr.string(mandatory = True, doc = "Digest of the LLVM source archive."),
        "strip_prefix": attr.string(mandatory = True, doc = "Top directory of the LLVM source archive."),
        "urls": attr.string_list(mandatory = True, doc = "URLs of the LLVM source archive."),
    },
)
