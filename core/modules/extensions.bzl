"""The dx_langs and dx_module_file module extensions."""

load(":langs_repo.bzl", "langs_repo")
load(":module_file_repo.bzl", "module_file_repo")

visibility("private")

_NON_LANGUAGES = ["appimage"]

def _manifest_dirs(mctx):
    """Returns the names of the top-level directories with a lang.json, and watches for new ones."""
    names = []
    for directory in mctx.path(Label("//:MODULE.bazel")).dirname.readdir():
        name = directory.basename
        if name.startswith(".") or name.startswith("bazel-") or not directory.is_dir:
            continue
        manifest = directory.get_child("lang.json")
        mctx.watch(manifest)
        if manifest.exists:
            names.append(name)
    return sorted(names)

def _manifests(names):
    return [Label("//{}:lang.json".format(name)) for name in names]

def _dx_langs_impl(mctx):
    langs_repo(
        name = "dx_langs",
        core_aspects = Label("//core/quality:core_aspects.json"),
        languages = _manifests([name for name in _manifest_dirs(mctx) if name not in _NON_LANGUAGES]),
        non_languages = _manifests(_NON_LANGUAGES),
        platforms = Label("//platforms:platforms.json"),
    )
    return mctx.extension_metadata(reproducible = True)

dx_langs = module_extension(
    implementation = _dx_langs_impl,
    doc = "Writes the @dx_langs repository.",
)

def _dx_module_file_impl(mctx):
    module_file_repo(name = "dx_module_file", module_file = Label("//:MODULE.bazel"))
    return mctx.extension_metadata(reproducible = True)

dx_module_file = module_extension(
    implementation = _dx_module_file_impl,
    doc = "Writes the @dx_module_file repository.",
)
