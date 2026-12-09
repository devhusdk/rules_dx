"""The cc_windows extension: the MSVC runtime and Windows SDK repositories, kept apart so windows_support is fetched only when they are."""

load("@dx_windows_support//windows/private/extensions:msvc_runtime.bzl", "MSVC_RUNTIME_CONFIGURE_ATTRS", "msvc_asan_repository", "msvc_runtime_repository")
load("@dx_windows_support//windows/private/extensions:windows_sdk.bzl", "WINDOWS_SDK_CONFIGURE_ATTRS", "windows_sdk_repository")
load("//cc/private/toolchain/msvc:repos.bzl", "ASAN_NAME", "RUNTIME_NAME", "SDK_NAME")
load("//core:license.bzl", "ACCEPTED_LABEL")

_HOSTS = ["arm64", "x64"]

def _tag(mctx, name):
    found = None
    for mod in mctx.modules:
        tags = getattr(mod.tags, name)
        if len(tags) > 1:
            fail("Only one cc_windows.{}(...) tag is supported per module.".format(name))
        if tags and (mod.is_root or found == None):
            found = tags[0]
        if tags and mod.is_root:
            break
    if found == None:
        fail("Missing cc_windows.{}(...) in MODULE.bazel".format(name))
    return found

def _host_tools(mctx):
    hosts = []
    for mod in mctx.modules:
        for tag in mod.tags.host_tools:
            for host in tag.hosts:
                if host not in hosts:
                    hosts.append(host)
    return sorted(hosts) if hosts else _HOSTS

def _cc_windows_impl(mctx):
    hosts = _host_tools(mctx)
    msvc_runtime = msvc_runtime_repository(mctx, RUNTIME_NAME, _tag(mctx, "msvc_runtime"), hosts, Label(ACCEPTED_LABEL))
    msvc_asan_repository(mctx, ASAN_NAME, _tag(mctx, "msvc_runtime"), Label(ACCEPTED_LABEL))
    windows_sdk = windows_sdk_repository(mctx, SDK_NAME, _tag(mctx, "windows_sdk"), hosts)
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
                    doc = "Host architectures (`x64`, `arm64`) whose MSVC and Windows SDK tools are kept. Values from all modules are combined.",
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
