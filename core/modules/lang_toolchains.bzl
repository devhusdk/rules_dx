"""Declares the toolchains of one language in //toolchains/<lang>."""

load("@dx_langs//:langs.bzl", "LANGS", "NON_LANGUAGES")
load(":platforms.bzl", "PLATFORMS")
load(":toolchain_rows.bzl", "toolchain_rows", "toolchains_error")

visibility("//toolchains/...")

def lang_toolchains(name):
    """Declares one toolchain() for each row of the toolchains block in <name>/lang.json."""
    spec = (LANGS | NON_LANGUAGES)[name]["toolchains"]
    error = toolchains_error(name, spec, PLATFORMS)
    if error:
        fail(error)
    for row in toolchain_rows(name, spec, PLATFORMS):
        native.toolchain(**{key: value for key, value in row.items() if value != None})
