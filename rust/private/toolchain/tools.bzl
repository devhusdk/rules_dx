"""The Rust releases behind the rules_dx toolchain hubs, and the `dx_rust_tools` repository that names them."""

load("@rules_rust//rust/private:repositories.bzl", "COMPANION_TOOLCHAIN_TYPES", "DEFAULT_TOOLCHAIN_TRIPLES", "rust_register_toolchains", "rustfmt_toolchain_tools_repository")
load("//core:repo.bzl", "hub_repo")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load("//core/modules:versions.bzl", "RUSTFMT_VERSION", "RUST_EDITION", "RUST_VERSION")
load(":hub.bzl", "COMPANIONS", "PLATFORM_TRIPLES", "RUST_ANALYZER", "TOOLS_HUB_NAME", "hub_toolchains", "is_msvc", "rustfmt_name", "target_constraints", "target_triples")

def exec_prefixes():
    """Returns the rules_rust repository prefix of each exec triple the hubs serve."""
    missing = [t for t in PLATFORM_TRIPLES.values() if t not in DEFAULT_TOOLCHAIN_TRIPLES]
    if missing:
        fail("rules_rust has no default toolchain for " + ", ".join(missing))
    return {triple: DEFAULT_TOOLCHAIN_TRIPLES[triple] for triple in PLATFORM_TRIPLES.values()}

def tools_repo(toolchain, prefixes):
    """Returns the rules_rust repository name of a hub toolchain, shortened as `compact_windows_names` and the MSVC aliases shorten it."""
    full_name = "{}__{}__{}".format(prefixes[toolchain.exec_triple], toolchain.target, toolchain.channel)
    if is_msvc(toolchain):
        return full_name, "rwm-{}".format(abs(hash(full_name)))
    if "windows" in toolchain.exec_triple:
        return full_name, "rw-{}".format(abs(hash(full_name)))
    return full_name, full_name

def rustfmt_repo(version, cell):
    """Returns the name of the repository with the pinned rustfmt for one host cell."""
    return "rustfmt_{}__{}_tools".format(version.replace("/", "-"), PLATFORM_TRIPLES[cell])

def _alias(name, actual):
    return 'alias(\n    name = "{}",\n    actual = "{}",\n)\n'.format(name, actual)

_RUST_LLD_TOOLCHAIN = """
rust_lld_toolchain(
    name = "{name}",
    toolchain = "@{repo}_tools//:rust_toolchain",
)
"""

def tools_build(toolchains, prefixes, rust_analyzer_repo, rustfmt_version):
    """Returns the BUILD file that names, by its hub name, the toolchain of each hub entry; MSVC toolchains link with `rust-lld`."""
    parts = [
        'load("{}", "rust_lld_toolchain")\n'.format(Label(":rust_lld.bzl")),
        'package(default_visibility = ["//visibility:public"])\n',
        _alias(RUST_ANALYZER, "@{}//:rust_analyzer_toolchain".format(rust_analyzer_repo)),
    ]
    for toolchain in toolchains:
        _, repo = tools_repo(toolchain, prefixes)
        if is_msvc(toolchain):
            parts.append(_RUST_LLD_TOOLCHAIN.format(name = toolchain.name, repo = repo))
        else:
            parts.append(_alias(toolchain.name, "@{}_tools//:rust_toolchain".format(repo)))
        for companion, kind in COMPANIONS.items():
            parts.append(_alias("{}__{}".format(toolchain.name, kind), "@{}_tools//:{}".format(repo, companion)))
    for cell in HOST_PLATFORMS:
        parts.append(_alias(rustfmt_name(cell), "@{}//:rustfmt_toolchain".format(rustfmt_repo(rustfmt_version, cell))))
    return "\n".join(parts)

def _dx_rust_tools_impl(module_ctx):
    if sorted(COMPANION_TOOLCHAIN_TYPES.keys()) != sorted(COMPANIONS.keys()):
        fail("rules_rust companion toolchains changed: " + ", ".join(sorted(COMPANION_TOOLCHAIN_TYPES.keys())))
    prefixes = exec_prefixes()
    toolchains = hub_toolchains(RUST_VERSION)
    rust_register_toolchains(
        edition = RUST_EDITION,
        extra_target_triples = target_constraints(target_triples()),
        rustfmt_version = RUSTFMT_VERSION,
        versions = [RUST_VERSION],
        compact_windows_names = True,
        aliases = dict([tools_repo(toolchain, prefixes) for toolchain in toolchains if is_msvc(toolchain)]),
        toolchain_triples = prefixes,
        rustfmt_toolchain_triples = {},
    )
    for cell in HOST_PLATFORMS:
        rustfmt_toolchain_tools_repository(name = rustfmt_repo(RUSTFMT_VERSION, cell), version = RUSTFMT_VERSION, exec_triple = PLATFORM_TRIPLES[cell])
    hub_repo(name = TOOLS_HUB_NAME, files = {"BUILD.bazel": tools_build(toolchains, prefixes, "rust_analyzer_{}_tools".format(RUST_VERSION.replace("/", "-")), RUSTFMT_VERSION)})
    return module_ctx.extension_metadata(reproducible = True)

dx_rust_tools = module_extension(
    implementation = _dx_rust_tools_impl,
    doc = "Declares the Rust releases of the rules_dx toolchain hubs and `dx_rust_tools`, which the hubs name; only a build that resolves a Rust toolchain evaluates it.",
)
