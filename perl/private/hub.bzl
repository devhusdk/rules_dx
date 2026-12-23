"""The hub of Perl toolchain targets that fetches a distribution only when its toolchain is used."""

load("@rules_perl//perl:platforms.bzl", "PLATFORMS")
load("//core:hub.bzl", "render_probe_hub")
load("//core:repo.bzl", "hub_repo")

visibility("private")

def _perl_toolchains_impl(module_ctx):
    toolchains = {platform.name: "@perl_" + platform.name + "//:toolchain_impl" for platform in PLATFORMS}
    hub_repo(name = "dx_perl_toolchains", files = {"BUILD.bazel": render_probe_hub(toolchains, "@rules_dx//perl/private:probe")})
    return module_ctx.extension_metadata(reproducible = True)

perl_toolchains = module_extension(implementation = _perl_toolchains_impl)
