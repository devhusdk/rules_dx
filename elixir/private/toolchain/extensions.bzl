"""The elixir module extension."""

load(":repos.bzl", "CREDO_NAME", "DIST_NAME", "credo_repo", "dist_repo")

visibility(["//elixir"])

def _elixir_impl(mctx):
    dist_repo(name = DIST_NAME)
    credo_repo(name = CREDO_NAME)
    return mctx.extension_metadata(reproducible = True)

elixir = module_extension(
    implementation = _elixir_impl,
    doc = "Creates the pinned Elixir tree and Credo.",
)
