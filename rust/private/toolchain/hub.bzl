"""The targets of `@rust_toolchains`, each that of the Rust toolchain the build uses."""

load("@rules_rs//rs/toolchains:toolchain_utils.bzl", "sanitize_version")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS", "PLATFORMS")

visibility("public")

_FLAG = Label("//rust/private/toolchain")

_TOOLS = {
    "cargo": "rustc:default_{release}_{version}_cargo_toolchain",
    "clippy": "rustc:default_{release}_{version}_clippy_toolchain",
    "clippy_bpf": "rustc:default_{release}_{version}_clippy_toolchain_bpf",
    "clippy_uefi": "rustc:default_{release}_{version}_clippy_toolchain_uefi",
    "rust": "rustc:default_{release}_{version}_rust_toolchain",
    "rust_analyzer": "rust-analyzer:{release}_{version}_rust_analyzer_toolchain",
    "rust_bootstrap": "rustc:default_{release}_{version}_rust_toolchain_bootstrap",
    "rust_bpf": "rustc:default_{release}_{version}_rust_toolchain_bpf",
    "rust_uefi": "rustc:default_{release}_{version}_rust_toolchain_uefi",
    "rust_uefi_bootstrap": "rustc:default_{release}_{version}_rust_toolchain_uefi_bootstrap",
    "rustfmt": "rustfmt:{release}_{version}_rustfmt_toolchain",
}

def _undeclared_toolchain_impl(ctx):
    fail("--@rules_dx//rust:toolchain names no Rust toolchain the root module declares. The declared toolchains are: {}.".format(", ".join(ctx.attr.declared)))

_undeclared_toolchain = rule(
    implementation = _undeclared_toolchain_impl,
    doc = "Fails a build whose flag names an undeclared toolchain.",
    attrs = {"declared": attr.string_list()},
)

def toolchain_hub(name, default, versions):
    """Declares one target per tool and host, each that of the toolchain `--@rules_dx//rust:toolchain` names, or of `default`."""
    native.config_setting(
        name = name + ".unset",
        flag_values = {_FLAG: ""},
    )
    for chosen in versions:
        native.config_setting(
            name = name + ".chosen." + chosen,
            flag_values = {_FLAG: chosen},
        )
    _undeclared_toolchain(
        name = name + ".undeclared",
        declared = sorted(versions),
        tags = ["manual"],
    )
    for platform in HOST_PLATFORMS:
        release = PLATFORMS[platform]["names"]["release"]
        for tool, target in _TOOLS.items():
            targets = {
                chosen: "@{}_rust_toolchains//{}".format(chosen, target.format(release = release, version = sanitize_version(version)))
                for chosen, version in versions.items()
            }
            native.alias(
                name = release + "_" + tool,
                actual = select({":{}.chosen.{}".format(name, chosen): label for chosen, label in targets.items()} | {
                    ":" + name + ".unset": targets[default],
                    "//conditions:default": ":" + name + ".undeclared",
                }),
                tags = ["manual"],
                visibility = ["//visibility:public"],
            )
