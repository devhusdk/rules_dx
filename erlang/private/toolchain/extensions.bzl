"""Module extension for erlang/private/toolchain."""

load("//core:repo.bzl", "hub_repo")
load("//elixir/private:hex.bzl", "hex_package")
load(":archives.bzl", "otp_beams_repo", "otp_repo")
load(":pins.bzl", "CELLS", "ERTS_VERSION", "HEX_SOURCES", "OTP_RELEASE", "OTP_VERSION")
load(":repos.bzl", "HEX_BUILD", "HUB_NAME", "cell_repository_name", "hub_build", "otp_pin")

visibility("private")

HEX_DEPS = {"dx_erlperf": ["@dx_erlang_argparse//:argparse"]}

HEX_EXTRA_APPS = {"dx_erlperf": ["compiler"]}

def _erlang_impl(mctx):
    for cell in sorted(CELLS.keys()):
        otp_repo(
            name = cell_repository_name(cell),
            erts_version = ERTS_VERSION,
            otp_release = OTP_RELEASE,
            otp_version = OTP_VERSION,
            pin = otp_pin(cell),
        )
    otp_beams_repo(name = "dx_erlang_modules", pin = otp_pin("linux_x86_64"))
    hub_repo(name = HUB_NAME, files = {"BUILD.bazel": hub_build()})
    for name, hex in sorted(HEX_SOURCES.items()):
        hex_package(
            name = name,
            build_file_content = HEX_BUILD.format(app = hex.package, version = hex.version, extra_apps = repr(HEX_EXTRA_APPS.get(name, [])), deps = repr(HEX_DEPS.get(name, []))),
            package = hex.package,
            sha256 = hex.sha256,
            version = hex.version,
        )
    return mctx.extension_metadata(reproducible = True)

erlang = module_extension(
    implementation = _erlang_impl,
    doc = "Creates the pinned OTP trees, the erl_nif hub and the erlperf Hex packages.",
)
