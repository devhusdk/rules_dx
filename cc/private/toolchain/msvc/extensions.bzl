"""The MSVC part of the cc extension."""

load("//cc/private/toolchain:pins.bzl", "MSVC_TOOLSET_VERSION", "WINDOWS_SDK_INCLUDE_VERSION")
load("//core:license.bzl", "accepted")
load("//core:repo.bzl", "hub_repo")
load(":repos.bzl", "HUB_NAME", "LICENSE", "LICENSE_URL", "RUNTIME_NAME", "SDK_NAME", "VCRUNTIME_NOTICE_FILE", "hub_build", "vcruntime_notice")

# A Label() on the cc_windows repos would evaluate that extension and fetch windows_support, so the canonical name is spelled out.
def _windows_repo(name):
    return Label("//:BUILD.bazel").repo_name + "+cc_windows+" + name

def msvc_hub(mctx):
    """Declares the MSVC toolchain hub repository."""
    if accepted(mctx, LICENSE):
        files = {
            "BUILD.bazel": hub_build(True, _windows_repo(RUNTIME_NAME), _windows_repo(SDK_NAME)),
            "NOTICE": "Microsoft Visual C++ and Windows SDK files, licensed under {}\nMSVC {}\nWindows SDK {}\n".format(LICENSE_URL, MSVC_TOOLSET_VERSION, WINDOWS_SDK_INCLUDE_VERSION),
            "REPO.bazel": "",
            VCRUNTIME_NOTICE_FILE: vcruntime_notice(),
        }
    else:
        files = {"BUILD.bazel": hub_build(False), VCRUNTIME_NOTICE_FILE: vcruntime_notice()}
    hub_repo(name = HUB_NAME, files = files)
