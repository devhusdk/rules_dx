"""One platform_support value per language, read by the support matrix and the language's compatibility select."""

load("//core/modules:langs.bzl", "LANGS")
load(":cells.bzl", "cell_setting", "compat_cases", "unknown_cells")
load(":platform_key.bzl", "platform_constraints", "platform_key")

visibility("public")

def lang_cells(lang):
    """Returns the platform ids a language's lang.json lists."""
    return LANGS[lang]["platforms"]

def lang_platforms(lang):
    """Returns {id: (os, cpu)} for the platforms a language's lang.json lists."""
    return {id: platform_key(id) for id in lang_cells(lang)}

def platform_support(label, symbol, any_of, settings, unsupported = None):
    """Returns the platforms a language's targets accept."""
    return struct(key = label + "%" + symbol, any_of = any_of, settings = settings, unsupported = unsupported)

def compatible_with(support):
    """Returns the target_compatible_with select of a platform_support."""
    return select(compat_cases(support.settings, support.unsupported))

def cells_support(label, symbol, pinned, cells, package, field = "exec_compatible_with", unsupported = None, settings = {}):
    """Returns the platform_support of the given pinned cells."""
    unknown = unknown_cells(pinned, cells)
    if unknown:
        fail("unknown cells: " + ", ".join(unknown))
    return platform_support(
        label,
        symbol,
        [getattr(pinned[cell], field) for cell in cells],
        [settings.get(cell, cell_setting(package, cell)) for cell in sorted(cells)],
        unsupported,
    )

def lang_support(lang, pinned, cells, package, field = "exec_compatible_with"):
    """Returns the platform_support of a language's pinned cells, keyed by its private defs.bzl and `<LANG>_COMPATIBLE_WITH`."""
    return cells_support("//%s/private:defs.bzl" % lang, "%s_COMPATIBLE_WITH" % lang.upper(), pinned, cells, package, field, lang)

def os_cpu_support(label, symbol, platforms, settings, unsupported):
    """Returns the platform_support of an {id: (os, cpu)} table matched by the given settings."""
    return platform_support(
        label,
        symbol,
        [platform_constraints(id) for id in sorted(platforms)],
        settings,
        unsupported,
    )
