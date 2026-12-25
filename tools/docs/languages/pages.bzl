"""The generated language pages of the docs site."""

load("@dx_langs//:langs.bzl", "LANGS", "NON_LANGUAGES")

visibility(["//docs", "//tools/docs/site", "//tools/docs/support_matrix"])

LANGUAGE_TITLES = {name: manifest["title"] for name, manifest in sorted((LANGS | NON_LANGUAGES).items())}

LANGUAGES = sorted(LANGUAGE_TITLES)
