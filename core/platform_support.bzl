"""One platform_support value per language, read by the language's compatibility select."""

load("//core/modules:langs.bzl", "LANGS")
load(":cells.bzl", "cell_setting", "compat_cases", "unknown_cells")
load(":platform_key.bzl", "platform_key")

visibility("public")

def lang_cells(lang):
    """Returns the platform ids a language's lang.json lists."""
    return LANGS[lang]["platforms"]

def lang_platforms(lang):
    """Returns {id: (os, cpu)} for the platforms a language's lang.json lists."""
    return {id: platform_key(id) for id in lang_cells(lang)}

def platform_support(settings, unsupported = None):
    """Returns the config settings a language's targets accept."""
    return struct(settings = settings, unsupported = unsupported)

def compatible_with(support):
    """Returns the target_compatible_with select of a platform_support."""
    return select(compat_cases(support.settings, support.unsupported))

def lang_support(lang, pinned, package = None):
    """Returns the platform_support of a language's pinned cells on its lang.json platforms."""
    cells = lang_cells(lang)
    unknown = unknown_cells(pinned, cells)
    if unknown:
        fail("unknown cells: " + ", ".join(unknown))
    package = package or "//%s/private/toolchain" % lang
    return platform_support([cell_setting(package, cell) for cell in sorted(cells)], lang)
