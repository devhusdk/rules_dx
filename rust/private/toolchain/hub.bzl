"""The rules_dx Rust toolchain hubs: every rules_dx host triple, their musl variants, the Android tuples and the iOS environments; they load nothing from rules_rust."""

load("//android/private/platforms:defs.bzl", "rust_triples")
load("//apple/private/ios:validate.bzl", "ios_rust_triples")
load("//core:repo.bzl", "hub_repo")
load("//core:toolchain_hub.bzl", "toolchain_target")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS", "PLATFORMS")
load("//core/modules:versions.bzl", "RUSTFMT_VERSION", "RUST_VERSION")

HUB_NAME = "dx_rust_toolchains"

MSVC_HUB_NAME = "dx_rust_msvc_toolchains"

MUSL_HUB_NAME = "dx_rust_musl_toolchains"

RUSTFMT_HUB_NAME = "dx_rustfmt_toolchains"

TOOLS_HUB_NAME = "dx_rust_tools"

PLATFORM_TRIPLES = {name: PLATFORMS[name]["rust"] for name in HOST_PLATFORMS}

MUSL_TRIPLES = {name: PLATFORMS[name]["libc"]["musl"]["rust"] for name in HOST_PLATFORMS if "musl" in PLATFORMS[name]["libc"]}

WASM_TRIPLES = {name: row["rust"] for name, row in PLATFORMS.items() if row["cpu"] == "wasm32"}

COMPANIONS = {
    "cargo_toolchain": "cargo",
    "clippy_toolchain": "clippy",
    "rustdoc_toolchain": "rustdoc",
}

RUST_ANALYZER = "rust_analyzer"

_TRIPLE_CONSTRAINTS = {row["rust"]: row["constraints"] for row in PLATFORMS.values()} | {
    variant["rust"]: row["constraints"] + variant["constraints"]
    for row in PLATFORMS.values()
    for variant in row["libc"].values()
}

_RUST_ENVIRONMENT_CONSTRAINTS = {
    "aarch64-apple-ios": ["@apple_support//constraints:device"],
    "aarch64-apple-ios-sim": ["@apple_support//constraints:simulator"],
    "wasm32-wasip1": ["//rust/platform:wasi_preview_1"],
    "x86_64-apple-ios": ["@apple_support//constraints:simulator"],
}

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

def triple_constraints(triple):
    """Returns the constraint labels of a Rust triple: its platform's, its libc's and the Apple environment or WASI version rules_rust adds."""
    if triple not in _TRIPLE_CONSTRAINTS:
        fail("no rules_dx platform has the Rust triple " + triple)
    return [str(Label(c)) for c in _TRIPLE_CONSTRAINTS[triple] + _RUST_ENVIRONMENT_CONSTRAINTS.get(triple, [])]

def target_constraints(triples):
    """Returns each triple's target constraints."""
    return {triple: triple_constraints(triple) for triple in triples}

def channel(version):
    """Returns the release channel of a Rust version."""
    return version.partition("/")[0] if version.startswith(("beta", "nightly")) else "stable"

def hub_toolchains(version):
    """Returns the exec cell, exec and target triples and hub name of every Rust toolchain the hubs register."""
    release = channel(version)
    return [
        struct(
            name = "rust_{}__{}__{}".format(cell, target, release),
            cell = cell,
            channel = release,
            exec_triple = PLATFORM_TRIPLES[cell],
            target = target,
        )
        for cell in HOST_PLATFORMS
        for target in target_triples()
    ]

def is_msvc(toolchain):
    """Returns whether a hub toolchain targets MSVC."""
    return toolchain.target.endswith("-pc-windows-msvc")

def _is_own_musl(toolchain):
    return MUSL_TRIPLES.get(toolchain.cell) == toolchain.target

def _tool(name):
    return "@{}//:{}".format(TOOLS_HUB_NAME, name)

def _toolchain_with_companions(toolchain, target_settings):
    constraints = dict(
        exec_compatible_with = triple_constraints(toolchain.exec_triple),
        target_compatible_with = triple_constraints(toolchain.target),
        target_settings = [str(Label("//rust/toolchain/channel:" + toolchain.channel))] + target_settings,
    )
    parts = [toolchain_target(name = toolchain.name, toolchain = _tool(toolchain.name), toolchain_type = str(Label("//rust/toolchain:rust")), **constraints)]
    for companion, kind in COMPANIONS.items():
        name = "{}__{}".format(toolchain.name, kind)
        parts.append(toolchain_target(name = name, toolchain = _tool(name), toolchain_type = str(Label("//rust/toolchain:" + kind)), **constraints))
    return "\n".join(parts)

def main_build(toolchains, target_settings):
    """Returns the BUILD file with the rust-analyzer toolchain and every non-MSVC toolchain with its companions."""
    parts = [toolchain_target(name = RUST_ANALYZER, toolchain = _tool(RUST_ANALYZER), toolchain_type = str(Label("//rust/toolchain:rust_analyzer")))]
    parts.extend([_toolchain_with_companions(t, target_settings) for t in toolchains if not is_msvc(t)])
    return "\n".join(parts)

def msvc_build(toolchains, target_settings):
    """Returns the BUILD file with each MSVC toolchain, which links with `rust-lld`, and its companions."""
    return "\n".join([_toolchain_with_companions(t, target_settings) for t in toolchains if is_msvc(t)])

def musl_build(toolchains, target_settings):
    """Returns the BUILD file with each toolchain whose target is the musl triple of its Linux execution platform, and its companions."""
    return "\n".join([_toolchain_with_companions(t, target_settings) for t in toolchains if _is_own_musl(t)])

def rustfmt_name(cell):
    """Returns the tools hub target of the pinned rustfmt for one host cell."""
    return "rustfmt_" + cell

def rustfmt_build():
    """Returns the BUILD file with one pinned rustfmt toolchain per host cell."""
    return "\n".join([
        toolchain_target(
            name = rustfmt_name(cell),
            toolchain = _tool(rustfmt_name(cell)),
            toolchain_type = str(Label("//rust/toolchain:rustfmt")),
            exec_compatible_with = triple_constraints(PLATFORM_TRIPLES[cell]),
        )
        for cell in HOST_PLATFORMS
    ])

def _dx_rust_toolchains_impl(module_ctx):
    toolchains = hub_toolchains(RUST_VERSION)
    target_settings = [str(Label("//config:toolchains_on"))]
    hub_repo(name = HUB_NAME, files = {"BUILD.bazel": main_build(toolchains, target_settings)})
    hub_repo(name = MSVC_HUB_NAME, files = {"BUILD.bazel": msvc_build(toolchains, target_settings)})
    hub_repo(name = MUSL_HUB_NAME, files = {"BUILD.bazel": musl_build(toolchains, target_settings)})
    hub_repo(name = RUSTFMT_HUB_NAME, files = {"BUILD.bazel": rustfmt_build()})
    return module_ctx.extension_metadata(reproducible = True)

dx_rust_toolchains = module_extension(
    implementation = _dx_rust_toolchains_impl,
    doc = "Declares the `dx_rust_toolchains` hub, the `dx_rust_msvc_toolchains` MSVC toolchains that link with `rust-lld`, the `dx_rust_musl_toolchains` that must precede its glibc toolchains and the `dx_rustfmt_toolchains` pinned rustfmt; each toolchain names a target in `@dx_rust_tools`, so registering them fetches no Rust release and not rules_rust.",
)
