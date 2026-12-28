"""The haskell module extension."""

load("//core:cell_archive.bzl", "cell_repo")
load("//core:pins.bzl", "LOCK_ATTRS", "create_hubs")
load(":boot.bzl", "ghc_package_configs_repo")
load(":hub.bzl", "HUB_NAME", "haskell_hub")
load(":lock.bzl", "declare_packages")
load(":pins.bzl", "ALL_CELLS", "CROSS_CELLS", "GHC_VERSION")
load(":repos.bzl", "cell_pin", "ghc_repo")

visibility(["//haskell"])

def _ghc_repos(name, **kwargs):
    profiling_repo = name + "_profiling"
    ghc_repo(name = name, profiling_repo = profiling_repo, version = GHC_VERSION, **kwargs)
    ghc_repo(name = profiling_repo, version = GHC_VERSION, **kwargs)

def _haskell_impl(mctx):
    for cell in sorted(ALL_CELLS):
        _ghc_repos(
            name = cell_repo(HUB_NAME, cell),
            cell = cell_pin(ALL_CELLS[cell]),
        )
    for name, cross in sorted(CROSS_CELLS.items()):
        _ghc_repos(
            name = cell_repo(HUB_NAME, name),
            cell = cell_pin(ALL_CELLS[cross.host]),
            target = cell_pin(ALL_CELLS[cross.target]),
            cc_target = cross.cc_target,
            llvm_backend = cross.llvm_backend,
        )
    haskell_hub(name = HUB_NAME)
    boot = ALL_CELLS["linux_x86_64"].ghc
    ghc_package_configs_repo(
        name = "dx_haskell_boot_packages",
        sha256 = boot.sha256,
        strip_prefix = boot.strip_prefix,
        urls = boot.urls,
    )
    return mctx.extension_metadata(reproducible = True)

haskell = module_extension(
    implementation = _haskell_impl,
    doc = "Creates the pinned GHC bindists and the hub of their library aliases.",
)

def _cabal_impl(mctx):
    def create(tag):
        declare_packages(mctx, tag)
        return [tag.name]

    return create_hubs(mctx, "cabal", create)

cabal = module_extension(
    implementation = _cabal_impl,
    tag_classes = {
        "lock": tag_class(
            attrs = LOCK_ATTRS | {
                "unoptimized": attr.bool(doc = "Whether to compile the packages with `-O0` in fastbuild. It suits tools that take longer to build than to run."),
            },
        ),
    },
    doc = "Builds the Hackage packages of cabal lock files.",
)
