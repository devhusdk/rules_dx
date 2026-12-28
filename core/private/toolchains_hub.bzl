"""The dx_toolchains extension: the one hub of every toolchain() rules_dx registers for consumers."""

load("@dx_pins_data//:pins_data.bzl", "PINS", "TOOLCHAINS")
load("//core:module_tags.bzl", "owner_tags")
load("//core:repo.bzl", "hub_repo")
load("//core:toolchain_hub.bzl", "pins_hub")
load("//tools/platforms/protoc:toolchains.bzl", "protoc_toolchains")

visibility("private")

def _dx_toolchains_impl(mctx):
    files = {"BUILD.bazel": "", "protoc/BUILD.bazel": protoc_toolchains()} | {
        name + "/BUILD.bazel": pins_hub(name, PINS[name]["cells"].keys(), str(Label(pin["toolchain_type"])), pin["compatible_with"])
        for name, pin in TOOLCHAINS.items()
    }
    for tag in owner_tags(mctx.modules, "dx_toolchains", "package", "rules_dx", lambda tag: tag.name):
        path = tag.name + "/BUILD.bazel"
        if path in files:
            fail("dx_toolchains: package {} already comes from a pin or protoc; found".format(tag.name), tag)
        files[path] = mctx.read(tag.build)
    hub_repo(name = "dx_toolchains", files = files)
    return mctx.extension_metadata(reproducible = True)

dx_toolchains = module_extension(
    implementation = _dx_toolchains_impl,
    doc = "Declares the `dx_toolchains` hub that rules_dx registers for consumers: one package per `package` tag, one for protoc and one per dx_pins pin with a toolchain_type.",
    tag_classes = {
        "package": tag_class(
            doc = "One package of the hub, registered as `@dx_toolchains//<name>:all`.",
            attrs = {
                "build": attr.label(mandatory = True, allow_single_file = True, doc = "BUILD file of the package; its labels resolve as in rules_dx."),
                "name": attr.string(mandatory = True, doc = "Package name."),
            },
        ),
    },
)
