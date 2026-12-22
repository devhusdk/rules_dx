"""The haskell module extension."""

load("//core:cell_archive.bzl", "cell_repo")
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
    for module in mctx.modules:
        for tag in module.tags.lock:
            declare_packages(mctx, tag)
    return mctx.extension_metadata(reproducible = True)

_lock = tag_class(
    doc = "Builds the Hackage packages of a cabal lock file and exposes them through a hub repository.",
    attrs = {
        "lock": attr.label(mandatory = True, allow_single_file = True, doc = "The lock file written by the cabal lock step."),
        "name": attr.string(mandatory = True, doc = "Name of the hub repository, which has one alias per package and per executable."),
    },
)

cabal = module_extension(
    implementation = _cabal_impl,
    tag_classes = {"lock": _lock},
    doc = "Builds the Hackage packages of cabal lock files.",
)
