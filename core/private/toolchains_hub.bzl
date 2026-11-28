"""The dx_toolchains extension: the one hub of every toolchain() rules_dx registers for consumers."""

load("//core:repo.bzl", "hub_repo")
load("//d/private/toolchain:repos.bzl", d_toolchains = "hub_build")
load("//elixir/private/toolchain:pins.bzl", "ELIXIR_CELLS")
load("//elixir/private/toolchain:repos.bzl", elixir_toolchains = "hub_build")
load("//lua/private/toolchain:toolchain.bzl", lua_toolchains = "lua_hub")
load("//msix/private:repos.bzl", msix_toolchains = "toolchains_hub_build")
load("//php/private/toolchain:cells.bzl", "PHP_CELLS")
load("//php/private/toolchain:repos.bzl", php_toolchains = "hub_build")
load("//swift/private/toolchain:extensions.bzl", swift_toolchains = "swift_hub")
load("//tools/platforms/protoc:toolchains.bzl", "protoc_toolchains")

_GENERATED = {
    "d": d_toolchains,
    "elixir": lambda: elixir_toolchains(ELIXIR_CELLS),
    "lua": lua_toolchains,
    "msix": msix_toolchains,
    "php": lambda: php_toolchains(PHP_CELLS.keys()),
    "protoc": protoc_toolchains,
    "swift": swift_toolchains,
}

def _dx_toolchains_impl(mctx):
    files = {"BUILD.bazel": ""} | {name + "/BUILD.bazel": build() for name, build in _GENERATED.items()}
    for mod in mctx.modules:
        for tag in mod.tags.package:
            if mod.name != "rules_dx":
                fail("dx_toolchains: {} sets package {}; only rules_dx declares the packages of @dx_toolchains".format(mod.name, tag.name))
            path = tag.name + "/BUILD.bazel"
            if path in files:
                fail("dx_toolchains: package {} is declared twice".format(tag.name))
            files[path] = mctx.read(tag.build)
    hub_repo(name = "dx_toolchains", files = files)
    return mctx.extension_metadata(reproducible = True)

dx_toolchains = module_extension(
    implementation = _dx_toolchains_impl,
    doc = "Declares the `dx_toolchains` hub that rules_dx registers for consumers: one package per `package` tag and per language whose toolchain() targets rules_dx generates.",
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
