"""The languages, core file families and non-languages of @dx_langs; load it from here, so that the visibility below holds."""

load("@dx_langs//:langs.bzl", _CORE_FAMILIES = "CORE_FAMILIES", _LANGS = "LANGS", _NON_LANGUAGES = "NON_LANGUAGES")

visibility(["//ansible/...", "//config/tests", "//core/...", "//haskell/...", "//julia/...", "//ocaml/...", "//ruby/...", "//tools/..."])

LANGS = _LANGS

CORE_FAMILIES = _CORE_FAMILIES

NON_LANGUAGES = _NON_LANGUAGES
