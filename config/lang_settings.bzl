"""Creates @dx_lang_settings, whose defs.bzl lists the languages whose rule set settings no shared transition names."""

visibility(["//config/tests"])

def lang_settings_bzl(value):
    """Returns defs.bzl for a DX_LANG_SETTINGS_OFF value."""
    off = [name for name in (value or "").split(",") if name]
    return '"""Languages whose rule set settings no shared transition names."""\n\nSETTINGS_OFF = {}\n'.format(json.encode(off))

def _dx_lang_settings_impl(rctx):
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", 'exports_files(["defs.bzl"])\n')
    rctx.file("defs.bzl", lang_settings_bzl(rctx.getenv("DX_LANG_SETTINGS_OFF")))
    return rctx.repo_metadata(reproducible = True)

dx_lang_settings = repository_rule(
    implementation = _dx_lang_settings_impl,
    environ = ["DX_LANG_SETTINGS_OFF"],
    doc = "Sets SETTINGS_OFF in defs.bzl to the languages --repo_env=DX_LANG_SETTINGS_OFF lists.",
)
