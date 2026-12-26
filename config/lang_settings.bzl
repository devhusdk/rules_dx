"""Creates @dx_lang_settings, whose defs.bzl lists the languages whose rule set settings no shared transition names, whose scala.bzl holds the Scala versions, and whose cc.bzl says whether a language needs C or C++."""

load("@dx_langs//:langs.bzl", "LANGS")

visibility(["//config/tests"])

_SCALA = """load("{config}", _SCALA_VERSION = "SCALA_VERSION", _SCALA_VERSIONS = "SCALA_VERSIONS")

SCALA_VERSION = _SCALA_VERSION

SCALA_VERSIONS = _SCALA_VERSIONS
""".format(config = str(Label("@rules_scala_config//:config.bzl")))

_NO_SCALA = """SCALA_VERSION = ""

SCALA_VERSIONS = []
"""

def _langs_off(value):
    return [name for name in (value or "").split(",") if name]

def lang_settings_bzl(value):
    """Returns defs.bzl for a DX_LANG_SETTINGS_OFF value."""
    return '"""Languages whose rule set settings no shared transition names."""\n\nSETTINGS_OFF = {}\n'.format(json.encode(_langs_off(value)))

def scala_versions_bzl(value):
    """Returns scala.bzl for a DX_LANG_SETTINGS_OFF value."""
    return '"""The Scala versions."""\n\n' + (_NO_SCALA if "scala" in _langs_off(value) else _SCALA)

def needs_cc(families, langs):
    """Returns whether a DX_FAMILIES value holds a language that needs a C or C++ toolchain. True as well when it holds no language."""
    names = [name for name in (families or "").split(",") if name in langs]
    return not names or any([langs[name].get("setup", {}).get("cc_toolchains", False) for name in names])

def _cc_bzl(families):
    return '"""Whether a language of the workspace needs a C or C++ toolchain."""\n\nNEEDS_CC = {}\n'.format(needs_cc(families, LANGS))

def _dx_lang_settings_impl(rctx):
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", 'exports_files(["cc.bzl", "defs.bzl", "scala.bzl"])\n')
    off = rctx.getenv("DX_LANG_SETTINGS_OFF")
    rctx.file("cc.bzl", _cc_bzl(rctx.getenv("DX_FAMILIES")))
    rctx.file("defs.bzl", lang_settings_bzl(off))
    rctx.file("scala.bzl", scala_versions_bzl(off))
    return rctx.repo_metadata(reproducible = True)

dx_lang_settings = repository_rule(
    implementation = _dx_lang_settings_impl,
    environ = ["DX_FAMILIES", "DX_LANG_SETTINGS_OFF"],
    doc = "Sets SETTINGS_OFF in defs.bzl to the languages --repo_env=DX_LANG_SETTINGS_OFF lists. With scala listed, scala.bzl has no Scala version and does not load @rules_scala_config. NEEDS_CC in cc.bzl follows the families of --repo_env=DX_FAMILIES.",
)
