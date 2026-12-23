"""The haskell module extension."""

load("//core:cell_archive.bzl", "cell_repo")
load("//core:pins.bzl", "create_hubs", "lock_tag")
load(":hub.bzl", "HUB_NAME", "haskell_hub")
load(":lock.bzl", "declare_packages")
load(":pins.bzl", "ALL_CELLS", "CROSS_CELLS", "GHC_VERSION")
load(":repos.bzl", "cell_pin", "ghc_repo")

visibility(["//haskell"])

def _haskell_impl(mctx):
    for cell in sorted(ALL_CELLS):
        ghc_repo(
            name = cell_repo(HUB_NAME, cell),
            cell = cell_pin(ALL_CELLS[cell]),
            version = GHC_VERSION,
        )
    for name, cross in sorted(CROSS_CELLS.items()):
        ghc_repo(
            name = cell_repo(HUB_NAME, name),
            cell = cell_pin(ALL_CELLS[cross.host]),
            target = cell_pin(ALL_CELLS[cross.target]),
            cc_target = cross.cc_target,
            llvm_backend = cross.llvm_backend,
            version = GHC_VERSION,
        )
    haskell_hub(name = HUB_NAME)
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
    tag_classes = {"lock": lock_tag},
    doc = "Builds the Hackage packages of cabal lock files.",
)
