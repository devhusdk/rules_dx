"""The dx_apple_xcode repository that holds the Xcode license gate and the selected Xcode version, and the apple module extension."""

load("@dx_pins_data//:dx_apple.bzl", "DATA")
load("//apple/private/provisioning:validate.bzl", "provisioning_version_is_dotted")
load("//core:license.bzl", "APPLE_XCODE", "accepted", "unaccepted")
load("//core:module_tags.bzl", "only_tag")
load("//core:repo.bzl", "hub_repo")

visibility(["//apple", "//apple/tests"])

HUB_NAME = "dx_apple_xcode"

LICENSE_URL = "https://www.apple.com/legal/sla/docs/xcode.pdf"

UNACCEPTED = unaccepted("dx_apple", "Xcode and Apple SDKs Agreement", LICENSE_URL, APPLE_XCODE)

def hub_build(licensed):
    """Returns the BUILD text of the dx_apple_xcode repository."""
    return 'load("{}", "xcode_license")\n\nexports_files(["version.bzl"])\n\nxcode_license(\n    name = "license",\n    error = {},\n    visibility = ["//visibility:public"],\n)\n'.format(
        str(Label(":license.bzl")),
        json.encode("" if licensed else UNACCEPTED),
    )

def selected_xcode(modules, default):
    """Returns the Xcode version of the root module's apple.xcode tag, or the default, and the error of a version that is not dotted."""
    tag = only_tag(modules, "apple", "xcode")
    if tag == None:
        return default, ""
    if not provisioning_version_is_dotted(tag.version):
        return "", "apple: xcode version '" + tag.version + "' is not a dotted version such as " + default
    return tag.version, ""

def _apple_impl(mctx):
    version, error = selected_xcode(mctx.modules, DATA["xcode_version"])
    if error:
        fail(error)
    hub_repo(name = HUB_NAME, files = {
        "BUILD.bazel": hub_build(accepted(mctx, APPLE_XCODE)),
        "version.bzl": '"""The Xcode version the apple extension selects."""\n\nXCODE_VERSION = {}\n'.format(json.encode(version)),
    })
    return mctx.extension_metadata(reproducible = True)

apple = module_extension(
    implementation = _apple_impl,
    doc = "Selects the Xcode every Apple rule builds with and gates those rules on the Xcode license.",
    tag_classes = {
        "xcode": tag_class(
            doc = "Selects the Xcode every Apple rule builds with. Only the root module's tag counts.",
            attrs = {"version": attr.string(doc = "Version of an installed Xcode, such as 16.4.", mandatory = True)},
        ),
    },
)
