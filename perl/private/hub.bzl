"""The hub of Perl toolchain targets that fetches a distribution only when its toolchain is used."""

load("@rules_perl//perl:platforms.bzl", "PLATFORMS")

HUB_NAME = "dx_perl_toolchains"

def hub_build(names):
    """Returns the BUILD file of the hub: one toolchain target per distribution.

    Args:
      names: The platform names of the distributions, each fetched into `@perl_<name>`.

    Returns:
      The text of the BUILD file.
    """
    lines = [
        'load("@rules_dx//perl/private:probe.bzl", "perl_probe")',
        "",
        'package(default_visibility = ["//visibility:public"])',
    ]
    for name in names:
        lines.append("""
perl_probe(
    name = "probe_{name}",
    distribution = "{name}",
)

alias(
    name = "{name}",
    actual = select({{
        "@rules_dx//perl/private:probe": ":probe_{name}",
        "//conditions:default": "@perl_{name}//:toolchain_impl",
    }}),
)""".format(name = name))
    return "\n".join(lines) + "\n"

def _hub_impl(rctx):
    rctx.file("BUILD.bazel", hub_build(rctx.attr.names))

perl_toolchain_hub = repository_rule(
    implementation = _hub_impl,
    attrs = {"names": attr.string_list(mandatory = True, doc = "Platform names of the distributions.")},
    doc = "Declares the toolchain target of each distribution without fetching it.",
)

def _perl_toolchains_impl(module_ctx):
    perl_toolchain_hub(name = HUB_NAME, names = [platform.name for platform in PLATFORMS])
    return module_ctx.extension_metadata(reproducible = True)

perl_toolchains = module_extension(implementation = _perl_toolchains_impl)
