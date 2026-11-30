"""The rules_dx Rust toolchain hub: every target triple of the Rust manifest platforms, their musl variants, the Android tuples and the iOS environments."""

load("@rules_rust//rust/platform:triple_mappings.bzl", "triple_to_constraint_set")
load("@rules_rust//rust/private:repositories.bzl", "COMPANION_TOOLCHAIN_TYPES", "DEFAULT_TOOLCHAIN_TRIPLES", "rust_register_toolchains")
load("//android/private/platforms:defs.bzl", "rust_triples")
load("//apple/private/ios:validate.bzl", "ios_rust_triples")
load("//core:repo.bzl", "hub_repo")
load("//core/modules:versions.bzl", "RUSTFMT_VERSION", "RUST_EDITION", "RUST_VERSION")

HUB_NAME = "dx_rust_toolchains"

MSVC_HUB_NAME = "dx_rust_msvc_toolchains"

PLATFORM_TRIPLES = {
    "linux_arm64": "aarch64-unknown-linux-gnu",
    "linux_x86_64": "x86_64-unknown-linux-gnu",
    "macos_arm64": "aarch64-apple-darwin",
    "windows_arm64": "aarch64-pc-windows-msvc",
    "windows_x86_64": "x86_64-pc-windows-msvc",
}

MUSL_TRIPLES = {
    "linux_arm64": "aarch64-unknown-linux-musl",
    "linux_x86_64": "x86_64-unknown-linux-musl",
}

def target_triples(rust_platforms):
    """Returns the sorted Rust target triples for the Rust manifest platforms, their musl variants and every Android and iOS triple."""
    unknown = [p for p in rust_platforms if p not in PLATFORM_TRIPLES]
    if unknown:
        fail("rust/lang.json platforms have no Rust triple: {}".format(", ".join(unknown)))
    triples = {PLATFORM_TRIPLES[p]: True for p in rust_platforms}
    triples.update({MUSL_TRIPLES[p]: True for p in rust_platforms if p in MUSL_TRIPLES})
    triples.update({t: True for t in rust_triples()})
    triples.update({t: True for t in ios_rust_triples()})
    return sorted(triples.keys())

def target_constraints(triples):
    """Returns each triple's target constraints; a musl triple also requires the musl libc."""
    musl = str(Label("@llvm//constraints/libc:musl"))
    return {triple: triple_to_constraint_set(triple) + ([musl] if triple.endswith("-linux-musl") else []) for triple in triples}

def msvc_toolchains(constraints, version):
    """Returns the name, short repository name and constraints of each hub toolchain whose target triple is MSVC."""
    channel = version.partition("/")[0] if version.startswith(("beta", "nightly")) else "stable"
    toolchains = []
    for exec_triple, prefix in DEFAULT_TOOLCHAIN_TRIPLES.items():
        for target in sorted({exec_triple: True} | constraints):
            if not target.endswith("-pc-windows-msvc"):
                continue
            full_name = "{}__{}__{}".format(prefix, target, channel)
            toolchains.append(struct(
                full_name = full_name,
                name = "rwm-{}".format(abs(hash(full_name))),
                channel = channel,
                exec_compatible_with = triple_to_constraint_set(exec_triple),
                target_compatible_with = constraints.get(target) or triple_to_constraint_set(target),
            ))
    return toolchains

_MSVC_TOOLCHAIN = """
rust_lld_toolchain(
    name = "{name}",
    toolchain = "@{name}_tools//:rust_toolchain",
)

toolchain(
    name = "{name}_toolchain",
    exec_compatible_with = {exec_compatible_with},
    target_compatible_with = {target_compatible_with},
    target_settings = {target_settings},
    toolchain = ":{name}",
    toolchain_type = "{toolchain_type}",
)
"""

_MSVC_COMPANION = """
toolchain(
    name = "{name}__{companion}",
    exec_compatible_with = {exec_compatible_with},
    target_compatible_with = {target_compatible_with},
    target_settings = {target_settings},
    toolchain = "@{name}_tools//:{companion}",
    toolchain_type = "{toolchain_type}",
)
"""

def msvc_build(toolchains, target_settings):
    """Returns the BUILD file that registers each MSVC toolchain through `rust_lld_toolchain`, with the cargo, clippy and rustdoc toolchains of its release."""
    parts = ['load("{}", "rust_lld_toolchain")\n'.format(Label("//rust/private/toolchain:rust_lld.bzl"))]
    for toolchain in toolchains:
        constraints = dict(
            name = toolchain.name,
            exec_compatible_with = repr(toolchain.exec_compatible_with),
            target_compatible_with = repr(toolchain.target_compatible_with),
            target_settings = repr([str(Label("@rules_rust//rust/toolchain/channel:" + toolchain.channel))] + target_settings),
        )
        parts.append(_MSVC_TOOLCHAIN.format(toolchain_type = Label("@rules_rust//rust:toolchain_type"), **constraints))
        for companion, companion_type in COMPANION_TOOLCHAIN_TYPES.items():
            parts.append(_MSVC_COMPANION.format(companion = companion, toolchain_type = Label(companion_type), **constraints))
    return "".join(parts)

def _dx_rust_toolchains_impl(module_ctx):
    manifest = json.decode(module_ctx.read(Label("//rust:lang.json")))
    constraints = target_constraints(target_triples(manifest["platforms"]))
    target_settings = [str(Label("//config:toolchains_on"))]
    msvc = msvc_toolchains(constraints, RUST_VERSION)
    rust_register_toolchains(
        hub_name = HUB_NAME,
        edition = RUST_EDITION,
        extra_target_triples = constraints,
        rustfmt_version = RUSTFMT_VERSION,
        target_settings = target_settings,
        versions = [RUST_VERSION],
        compact_windows_names = True,
        aliases = {toolchain.full_name: toolchain.name for toolchain in msvc},
        toolchain_triples = DEFAULT_TOOLCHAIN_TRIPLES,
    )
    hub_repo(name = MSVC_HUB_NAME, files = {"BUILD.bazel": msvc_build(msvc, target_settings)})
    return module_ctx.extension_metadata(reproducible = True)

dx_rust_toolchains = module_extension(
    implementation = _dx_rust_toolchains_impl,
    doc = "Declares the `dx_rust_toolchains` hub and the `dx_rust_msvc_toolchains` MSVC toolchains that link with `rust-lld`, which rules_dx registers for consumers.",
)
