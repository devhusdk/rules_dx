"""Creates @dx_lang_settings, whose defs.bzl lists the languages whose rule set settings no shared transition names, whose scala.bzl holds the Scala versions, and whose families.bzl holds the languages of the workspace."""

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

def _families_bzl(value):
    return '"""The languages of the workspace, separated by commas."""\n\nFAMILIES = {}\n'.format(json.encode(value or ""))

def _dx_lang_settings_impl(rctx):
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", 'exports_files(["defs.bzl", "families.bzl", "scala.bzl"])\n')
    off = rctx.getenv("DX_LANG_SETTINGS_OFF")
    rctx.file("defs.bzl", lang_settings_bzl(off))
    rctx.file("families.bzl", _families_bzl(rctx.getenv("DX_FAMILIES")))
    rctx.file("scala.bzl", scala_versions_bzl(off))
    return rctx.repo_metadata(reproducible = True)

dx_lang_settings = repository_rule(
    implementation = _dx_lang_settings_impl,
    environ = ["DX_FAMILIES", "DX_LANG_SETTINGS_OFF"],
    doc = "Sets SETTINGS_OFF in defs.bzl to the languages --repo_env=DX_LANG_SETTINGS_OFF lists. With scala listed, scala.bzl has no Scala version and does not load @rules_scala_config. FAMILIES in families.bzl is the value of --repo_env=DX_FAMILIES.",
)
