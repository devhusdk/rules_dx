"""The rules_dx Rust toolchain hub: every rules_dx host triple, their musl variants, the Android tuples and the iOS environments."""

load("@rules_rust//rust/platform:triple_mappings.bzl", "triple_to_constraint_set")
load("@rules_rust//rust/private:repositories.bzl", "COMPANION_TOOLCHAIN_TYPES", "DEFAULT_TOOLCHAIN_TRIPLES", "rust_register_toolchains", "rustfmt_toolchain_tools_repository")
load("//android/private/platforms:defs.bzl", "rust_triples")
load("//apple/private/ios:validate.bzl", "ios_rust_triples")
load("//core:repo.bzl", "hub_repo")
load("//core:toolchain_hub.bzl", "toolchain_target")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS", "PLATFORMS")
load("//core/modules:versions.bzl", "RUSTFMT_VERSION", "RUST_EDITION", "RUST_VERSION")

HUB_NAME = "dx_rust_toolchains"

MSVC_HUB_NAME = "dx_rust_msvc_toolchains"

MUSL_HUB_NAME = "dx_rust_musl_toolchains"

RUSTFMT_HUB_NAME = "dx_rustfmt_toolchains"

PLATFORM_TRIPLES = {name: PLATFORMS[name]["rust"] for name in HOST_PLATFORMS}

EXEC_TRIPLES = {triple: prefix for triple, prefix in DEFAULT_TOOLCHAIN_TRIPLES.items() if triple in PLATFORM_TRIPLES.values()}

MUSL_TRIPLES = {name: PLATFORMS[name]["libc"]["musl"]["rust"] for name in HOST_PLATFORMS if "musl" in PLATFORMS[name]["libc"]}

WASM_TRIPLES = {name: row["rust"] for name, row in PLATFORMS.items() if row["cpu"] == "wasm32"}

_LIBC_CONSTRAINTS = {variant["rust"]: variant["constraints"] for row in PLATFORMS.values() for variant in row["libc"].values()}

def _platform_and_mobile_triples(rust_platforms):
    unknown = [p for p in rust_platforms if p not in PLATFORM_TRIPLES]
    if unknown:
        fail("platforms have no Rust triple: {}".format(", ".join(unknown)))
    triples = {PLATFORM_TRIPLES[p]: True for p in rust_platforms}
    triples.update({t: True for t in rust_triples()})
    triples.update({t: True for t in ios_rust_triples()})
    return triples

def target_triples():
    """Returns the sorted Rust target triples for every rules_dx host, their musl variants and every Android, iOS and wasm triple."""
    triples = _platform_and_mobile_triples(HOST_PLATFORMS)
    triples.update({MUSL_TRIPLES[p]: True for p in HOST_PLATFORMS if p in MUSL_TRIPLES})
    triples.update({t: True for t in WASM_TRIPLES.values()})
    return sorted(triples.keys())

def crate_triples():
    """Returns the sorted triples a crate hub resolves for: every rules_dx host triple, every Android, iOS and wasm triple; a musl build selects its glibc triple's dependencies, as rules_rust has no musl platform setting."""
    triples = _platform_and_mobile_triples(HOST_PLATFORMS)
    triples.update({t: True for t in WASM_TRIPLES.values()})
    return sorted(triples.keys())

def target_constraints(triples):
    """Returns each triple's target constraints; a libc variant triple also requires its libc."""
    return {triple: triple_to_constraint_set(triple) + [str(Label(c)) for c in _LIBC_CONSTRAINTS.get(triple, [])] for triple in triples}

def _hub_toolchains(constraints, version, keep):
    channel = version.partition("/")[0] if version.startswith(("beta", "nightly")) else "stable"
    toolchains = []
    for exec_triple, prefix in EXEC_TRIPLES.items():
        for target in sorted({exec_triple: True} | constraints):
            if not keep(exec_triple, target):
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

def msvc_toolchains(constraints, version):
    """Returns the name, short repository name and constraints of each hub toolchain whose target triple is MSVC."""
    return _hub_toolchains(constraints, version, lambda _exec, target: target.endswith("-pc-windows-msvc"))

def musl_toolchains(constraints, version):
    """Returns the name and constraints of each hub toolchain whose target is the musl triple of its Linux execution platform."""
    own = {PLATFORM_TRIPLES[cell]: triple for cell, triple in MUSL_TRIPLES.items()}
    return _hub_toolchains(constraints, version, lambda exec_triple, target: own.get(exec_triple) == target and target in constraints)

# Bazel cannot filter toolchains by an alias type, so the real types are named.
_REAL_TYPES = {
    "cargo_toolchain": "//rust/toolchain:cargo",
    "clippy_toolchain": "//rust/toolchain:clippy",
    "rustdoc_toolchain": "//rust/toolchain:rustdoc",
}

def _toolchain_with_companions(name, prefix, rust_toolchain, toolchain, target_settings):
    constraints = dict(
        exec_compatible_with = toolchain.exec_compatible_with,
        target_compatible_with = toolchain.target_compatible_with,
        target_settings = [str(Label("@rules_rust//rust/toolchain/channel:" + toolchain.channel))] + target_settings,
    )
    parts = [toolchain_target(name = name, toolchain = rust_toolchain, toolchain_type = str(Label("//rust/toolchain:rust")), **constraints)]
    for companion in COMPANION_TOOLCHAIN_TYPES:
        parts.append(toolchain_target(name = prefix + "__" + companion, toolchain = "@{}_tools//:{}".format(prefix, companion), toolchain_type = str(Label(_REAL_TYPES[companion])), **constraints))
    return "\n".join(parts)

_RUST_LLD_TOOLCHAIN = """
rust_lld_toolchain(
    name = "{name}",
    toolchain = "@{name}_tools//:rust_toolchain",
)
"""

def msvc_build(toolchains, target_settings):
    """Returns the BUILD file that registers each MSVC toolchain through `rust_lld_toolchain`, with the cargo, clippy and rustdoc toolchains of its release."""
    parts = ['load("{}", "rust_lld_toolchain")\n'.format(Label("//rust/private/toolchain:rust_lld.bzl"))]
    for toolchain in toolchains:
        parts.append(_RUST_LLD_TOOLCHAIN.format(name = toolchain.name))
        parts.append("\n" + _toolchain_with_companions(toolchain.name + "_toolchain", toolchain.name, ":" + toolchain.name, toolchain, target_settings))
    return "".join(parts)

def musl_build(toolchains, target_settings):
    """Returns the BUILD file with each musl toolchain and the companion toolchains of its release."""
    return "\n".join([
        _toolchain_with_companions(toolchain.full_name, toolchain.full_name, "@{}_tools//:rust_toolchain".format(toolchain.full_name), toolchain, target_settings)
        for toolchain in toolchains
    ])

def rustfmt_repo(version, cell):
    """Returns the name of the repository with the pinned rustfmt for one host cell."""
    return "rustfmt_{}__{}_tools".format(version.replace("/", "-"), PLATFORM_TRIPLES[cell])

def rustfmt_build(version):
    """Returns the BUILD file with one pinned rustfmt toolchain per host cell."""
    return "\n".join([
        toolchain_target(
            name = "rustfmt_" + cell,
            toolchain = "@{}//:rustfmt_toolchain".format(rustfmt_repo(version, cell)),
            toolchain_type = str(Label("//rust/toolchain:rustfmt")),
            exec_compatible_with = triple_to_constraint_set(PLATFORM_TRIPLES[cell]),
        )
        for cell in HOST_PLATFORMS
    ])

def _dx_rust_toolchains_impl(module_ctx):
    constraints = target_constraints(target_triples())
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
        toolchain_triples = EXEC_TRIPLES,
        rustfmt_toolchain_triples = {},
    )
    hub_repo(name = MSVC_HUB_NAME, files = {"BUILD.bazel": msvc_build(msvc, target_settings)})
    hub_repo(name = MUSL_HUB_NAME, files = {"BUILD.bazel": musl_build(musl_toolchains(constraints, RUST_VERSION), target_settings)})
    for cell in HOST_PLATFORMS:
        rustfmt_toolchain_tools_repository(name = rustfmt_repo(RUSTFMT_VERSION, cell), version = RUSTFMT_VERSION, exec_triple = PLATFORM_TRIPLES[cell])
    hub_repo(name = RUSTFMT_HUB_NAME, files = {"BUILD.bazel": rustfmt_build(RUSTFMT_VERSION)})
    return module_ctx.extension_metadata(reproducible = True)

dx_rust_toolchains = module_extension(
    implementation = _dx_rust_toolchains_impl,
    doc = "Declares the `dx_rust_toolchains` hub, the `dx_rust_msvc_toolchains` MSVC toolchains that link with `rust-lld`, the `dx_rust_musl_toolchains` that must precede its glibc toolchains and the `dx_rustfmt_toolchains` pinned rustfmt, which rules_dx registers for consumers.",
)
