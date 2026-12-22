"""The elixir module extension."""

load(":pins.bzl", "CREDO_PACKAGES", "ELIXIR", "ELIXIR_VERSION")
load(":repos.bzl", "CREDO_NAME", "DIST_NAME", "credo_repo", "dist_repo")

visibility(["//elixir"])

def _elixir_impl(mctx):
    dist_repo(
        name = DIST_NAME,
        sha256 = ELIXIR["sha256"],
        urls = ELIXIR["urls"],
        version = ELIXIR_VERSION,
    )
    credo_repo(name = CREDO_NAME, packages = json.encode(CREDO_PACKAGES))
    return mctx.extension_metadata(reproducible = True)

elixir = module_extension(
    implementation = _elixir_impl,
    doc = "Creates the pinned Elixir tree and Credo.",
)
