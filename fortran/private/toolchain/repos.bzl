"""Hermetic flang-rt source acquisition."""

load("//core:fetch.bzl", "fetch_pinned")

visibility(["//fortran/tests"])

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

def flang_rt_sources(pin, archive):
    """Returns where flang-rt is extracted from: the prebuilt archive when it was built from the pinned LLVM sources, else those sources."""
    if archive and archive.inputs_sha256 == pin["sha256"]:
        return struct(sha256 = archive.sha256, strip_prefix = "", urls = archive.urls)
    return struct(sha256 = pin["sha256"], strip_prefix = pin["strip_prefix"], urls = pin["urls"])

def _flang_rt_impl(rctx):
    source = "_src/" + rctx.attr.urls[0].rpartition("/")[2]
    fetch_pinned(rctx, urls = rctx.attr.urls, sha256 = rctx.attr.sha256, download_as = source)
    for tree in _TREES:
        rctx.extract(source, output = tree, strip_prefix = "/".join([part for part in [rctx.attr.strip_prefix, tree] if part]))
    rctx.delete("_src")
    for patch in rctx.attr.patches:
        rctx.patch(patch, strip = 1)
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", flang_rt_build(rctx.read(rctx.attr.build_file), HUB_NAME))
    return rctx.repo_metadata(reproducible = True)

flang_rt_repo = repository_rule(
    implementation = _flang_rt_impl,
    doc = "Extracts flang-rt and the Flang and libc headers it includes from the pinned LLVM sources, or from the prebuilt archive of them.",
    attrs = {
        "build_file": attr.label(mandatory = True, doc = "BUILD file for the flang-rt sources."),
        "patches": attr.label_list(doc = "Patches applied in order with strip 1 to the extracted sources."),
        "sha256": attr.string(mandatory = True, doc = "Digest of the archive."),
        "strip_prefix": attr.string(mandatory = True, doc = "Top directory of the archive, or empty."),
        "urls": attr.string_list(mandatory = True, doc = "URLs of the archive."),
    },
)
