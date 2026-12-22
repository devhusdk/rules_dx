"""Creates @dx_lang_settings, whose defs.bzl lists the languages whose rule set settings no shared transition names."""

load("//core/modules:langs.bzl", "LANGS")

visibility(["//config/tests"])

SETTINGS_LANGS = sorted([
    name
    for name, lang in LANGS.items()
    if lang.get("setup", {}).get("build_settings", False)
])

def lang_settings_bzl(value):
    """Returns defs.bzl for a DX_LANG_SETTINGS_OFF value, or None when it names a language without build settings."""
    off = [name for name in (value or "").split(",") if name]
    if [name for name in off if name not in SETTINGS_LANGS]:
        return None
    return '"""Languages whose rule set settings no shared transition names."""\n\nSETTINGS_OFF = {}\n'.format(json.encode(off))

def _dx_lang_settings_impl(rctx):
    value = rctx.getenv("DX_LANG_SETTINGS_OFF")
    bzl = lang_settings_bzl(value)
    if bzl == None:
        fail("dx_lang_settings: --repo_env=DX_LANG_SETTINGS_OFF takes a comma-separated list of {}, not {}".format(", ".join(SETTINGS_LANGS), value))
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", 'exports_files(["defs.bzl"])\n')
    rctx.file("defs.bzl", bzl)
    return rctx.repo_metadata(reproducible = True)

dx_lang_settings = repository_rule(
    implementation = _dx_lang_settings_impl,
    environ = ["DX_LANG_SETTINGS_OFF"],
    doc = "Sets SETTINGS_OFF in defs.bzl to the languages --repo_env=DX_LANG_SETTINGS_OFF lists.",
)
