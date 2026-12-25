"""The cc_windows extension: the MSVC runtime and Windows SDK repositories."""

load("@dx_windows_support//windows/private/extensions:msvc_runtime.bzl", "MSVC_RUNTIME_CONFIGURE_ATTRS", "msvc_asan_repository", "msvc_runtime_repository")
load("@dx_windows_support//windows/private/extensions:windows_sdk.bzl", "WINDOWS_SDK_CONFIGURE_ATTRS", "windows_sdk_repository")
load("//cc/private/toolchain/msvc:repos.bzl", "ASAN_NAME", "RUNTIME_NAME", "SDK_NAME")
load("//core:license.bzl", "ACCEPTED_LABEL")
load("//core:module_tags.bzl", "merged_list", "only_tag", "root_tags")

visibility(["//cc", "//cc/tests"])

_HOSTS = ["arm64", "x64"]

def _tag(modules, name):
    tag = only_tag(modules, "cc_windows", name, owner = "rules_dx")
    if tag == None:
        fail("Missing cc_windows.{}(...) in MODULE.bazel".format(name))
    return tag

def _host_tools(modules):
    if not any([tag.hosts for tag in root_tags(modules, "host_tools")]):
        return _HOSTS
    return sorted(merged_list(modules, "host_tools", "hosts", _HOSTS))

def selected_tags(modules):
    """Returns struct(hosts, msvc_runtime, windows_sdk): the hosts whose tools are kept and the one tag of each repository."""
    return struct(
        hosts = _host_tools(modules),
        msvc_runtime = _tag(modules, "msvc_runtime"),
        windows_sdk = _tag(modules, "windows_sdk"),
    )

def _cc_windows_impl(mctx):
    selected = selected_tags(mctx.modules)
    msvc_runtime = msvc_runtime_repository(mctx, RUNTIME_NAME, selected.msvc_runtime, selected.hosts, Label(ACCEPTED_LABEL))
    msvc_asan_repository(mctx, ASAN_NAME, selected.msvc_runtime, ["x64"], Label(ACCEPTED_LABEL))
    windows_sdk = windows_sdk_repository(mctx, SDK_NAME, selected.windows_sdk, selected.hosts)
    if not msvc_runtime.reproducible:
        fail("cc_windows.msvc_runtime needs pins or visual_studio_installer_manifest_url with visual_studio_installer_manifest_integrity")
    if not windows_sdk.reproducible:
        fail("cc_windows.windows_sdk needs pins or windows_sdk_integrity")
    return mctx.extension_metadata(
        facts = {},
        reproducible = True,
    )

cc_windows = module_extension(
    implementation = _cc_windows_impl,
    tag_classes = {
        "host_tools": tag_class(
            attrs = {
                "hosts": attr.string_list(
                    mandatory = True,
                    doc = "Host architectures (`x64`, `arm64`) whose MSVC and Windows SDK tools are kept. The root module narrows them; the values of its dependencies are added.",
                ),
            },
            doc = "Keeps the MSVC and Windows SDK tools for the given hosts only.",
        ),
        "msvc_runtime": tag_class(
            attrs = MSVC_RUNTIME_CONFIGURE_ATTRS,
            doc = "Configures the dx_msvc_runtime and dx_msvc_asan repositories.",
        ),
        "windows_sdk": tag_class(
            attrs = WINDOWS_SDK_CONFIGURE_ATTRS,
            doc = "Configures the dx_windows_sdk repository.",
        ),
    },
    doc = "Declares the pinned MSVC runtime and Windows SDK repositories.",
)
