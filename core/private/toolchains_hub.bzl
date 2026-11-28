"""The dx_toolchains extension: the one hub of every toolchain() rules_dx registers for consumers."""

load("@dx_pins_data//:pins.bzl", "PINS", "TOOLCHAINS")
load("//core:repo.bzl", "hub_repo")
load("//core:toolchain.bzl", "pins_hub")
load("//d/private/toolchain:repos.bzl", d_toolchains = "hub_build")
load("//elixir/private/toolchain:pins.bzl", "ELIXIR_CELLS")
load("//elixir/private/toolchain:repos.bzl", elixir_toolchains = "hub_build")
load("//erlang/private/toolchain:repos.bzl", erlang_toolchains = "toolchains_build")
load("//haskell/private/toolchain:repos.bzl", haskell_toolchains = "toolchains_build")
load("//lua/private/toolchain:toolchain.bzl", lua_toolchains = "lua_hub")
load("//msix/private:repos.bzl", msix_toolchains = "toolchains_hub_build")
load("//ocaml/private/toolchain:repos.bzl", ocaml_toolchains = "toolchains_build")
load("//php/private/toolchain:cells.bzl", "PHP_CELLS")
load("//php/private/toolchain:repos.bzl", php_toolchains = "hub_build")
load("//swift/private/toolchain:extensions.bzl", swift_toolchains = "swift_hub")
load("//tools/platforms/protoc:toolchains.bzl", "protoc_toolchains")

_GENERATED = {
    "d": d_toolchains,
    "elixir": lambda: elixir_toolchains(ELIXIR_CELLS),
    "erlang": erlang_toolchains,
    "haskell": haskell_toolchains,
    "lua": lua_toolchains,
    "msix": msix_toolchains,
    "ocaml": ocaml_toolchains,
    "php": lambda: php_toolchains(PHP_CELLS.keys()),
    "protoc": protoc_toolchains,
    "swift": swift_toolchains,
}

def _dx_toolchains_impl(mctx):
    files = {"BUILD.bazel": ""} | {name + "/BUILD.bazel": build() for name, build in _GENERATED.items()} | {
        name + "/BUILD.bazel": pins_hub(name, PINS[name]["cells"].keys(), pin["toolchain_type"], pin["compatible_with"])
        for name, pin in TOOLCHAINS.items()
    }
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
    doc = "Declares the `dx_toolchains` hub that rules_dx registers for consumers: one package per `package` tag, per language whose toolchain() targets rules_dx generates and per dx_pins pin with a toolchain_type.",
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
