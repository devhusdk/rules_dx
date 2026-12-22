"""Module extension for fortran/private/toolchain."""

load(":pins.bzl", "FLANG", "FLANG_RT")
load(":repos.bzl", "FLANG_RT_NAME", "flang_rt_repo")

visibility(["//fortran"])

def _fortran_impl(mctx):
    flang_rt_repo(
        name = FLANG_RT_NAME,
        build_file = Label("//fortran/private:flang_rt.BUILD.bazel"),
        flang_sha256 = FLANG["sha256"],
        flang_strip_prefix = FLANG["strip_prefix"],
        flang_urls = FLANG["urls"],
        sha256 = FLANG_RT["sha256"],
        strip_prefix = FLANG_RT["strip_prefix"],
        urls = FLANG_RT["urls"],
    )
    return mctx.extension_metadata(reproducible = True)

fortran = module_extension(
    implementation = _fortran_impl,
    doc = "Creates the flang-rt sources built with the exec Flang of the dx_pins toolchain hub.",
)
