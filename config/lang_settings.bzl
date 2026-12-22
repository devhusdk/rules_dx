"""Creates @dx_lang_settings, whose defs.bzl lists the languages whose rule set settings no shared transition names, and holds the Scala versions."""

visibility(["//config/tests"])

_SCALA = """load("{config}", _SCALA_VERSION = "SCALA_VERSION", _SCALA_VERSIONS = "SCALA_VERSIONS")

SCALA_VERSION = _SCALA_VERSION

SCALA_VERSIONS = _SCALA_VERSIONS
""".format(config = str(Label("@rules_scala_config//:config.bzl")))

_NO_SCALA = """SCALA_VERSION = ""

SCALA_VERSIONS = []
"""

def lang_settings_bzl(value):
    """Returns defs.bzl for a DX_LANG_SETTINGS_OFF value."""
    off = [name for name in (value or "").split(",") if name]
    return '"""The Scala versions, and the languages whose rule set settings no shared transition names."""\n\n{}\nSETTINGS_OFF = {}\n'.format(
        _NO_SCALA if "scala" in off else _SCALA,
        json.encode(off),
    )

def _dx_lang_settings_impl(rctx):
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", 'exports_files(["defs.bzl"])\n')
    rctx.file("defs.bzl", lang_settings_bzl(rctx.getenv("DX_LANG_SETTINGS_OFF")))
    return rctx.repo_metadata(reproducible = True)

dx_lang_settings = repository_rule(
    implementation = _dx_lang_settings_impl,
    environ = ["DX_LANG_SETTINGS_OFF"],
    doc = "Sets SETTINGS_OFF in defs.bzl to the languages --repo_env=DX_LANG_SETTINGS_OFF lists. With scala listed, defs.bzl has no Scala version and does not load @rules_scala_config.",
)
