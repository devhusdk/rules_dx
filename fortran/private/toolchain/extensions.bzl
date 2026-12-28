"""Module extension for fortran/private/toolchain."""

load("//cli/prebuilt:hub.bzl", "archive_pin", "read_prebuilt")
load(":pins.bzl", "FLANG_RT")
load(":repos.bzl", "FLANG_RT_NAME", "flang_rt_repo", "flang_rt_sources")

visibility("private")

def _flang_rt_archive(prebuilt):
    pin = archive_pin(prebuilt, "flang_rt", "any")
    if not pin:
        return None
    return struct(inputs_sha256 = prebuilt["tools"]["flang_rt"]["inputs_sha256"], sha256 = pin.sha256, urls = pin.urls)

def _fortran_impl(mctx):
    prebuilt = json.decode(mctx.read(Label("//cli/prebuilt:prebuilt.json")))
    error = read_prebuilt(prebuilt).error
    if error:
        fail(error)
    consumed = flang_rt_sources(FLANG_RT, _flang_rt_archive(prebuilt))
    flang_rt_repo(
        name = FLANG_RT_NAME,
        build_file = Label("//fortran/private:flang_rt.BUILD.bazel"),
        patches = [Label(patch) for patch in FLANG_RT.get("patches", [])],
        sha256 = consumed.sha256,
        strip_prefix = consumed.strip_prefix,
        urls = consumed.urls,
    )
    flang_rt_repo(
        name = FLANG_RT_NAME + "_source",
        build_file = Label("//fortran/private:flang_rt_source.BUILD.bazel"),
        sha256 = FLANG_RT["sha256"],
        strip_prefix = FLANG_RT["strip_prefix"],
        urls = FLANG_RT["urls"],
    )
    return mctx.extension_metadata(reproducible = True)

fortran = module_extension(
    implementation = _fortran_impl,
    doc = "Creates the flang-rt sources built with the exec Flang of the dx_pins toolchain hub.",
)
