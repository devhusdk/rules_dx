"""The dx_langs module extension."""

load(":langs_repo.bzl", "langs_repo")
load(":languages.bzl", "LANGUAGES", "NON_LANGUAGES")

visibility("private")

def _manifests(names):
    return [Label("//{}:lang.json".format(name)) for name in names]

def _dx_langs_impl(mctx):
    langs_repo(
        name = "dx_langs",
        core_aspects = Label("//core/quality:core_aspects.json"),
        languages = _manifests(LANGUAGES),
        non_languages = _manifests(NON_LANGUAGES),
    )
    return mctx.extension_metadata(reproducible = True)

dx_langs = module_extension(
    implementation = _dx_langs_impl,
    doc = "Writes the @dx_langs repository.",
)
