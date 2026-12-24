"""Files of the pinned GCC archives that no build reads, deleted after extraction."""

visibility(["//cc/tests"])

GCC_UNUSED_FILES = [
    "bin/{binary_prefix}lto-dump",
    "share/info",
    "share/locale",
    "share/man/man1",
    "sysroot/usr/share/doc",
    "sysroot/usr/share/i18n",
    "sysroot/usr/share/info",
    "sysroot/usr/share/locale",
    "sysroot/usr/share/man",
]

_GPROFNG_TOOLS = ["gprofng", "gprofng-gmon"] + [
    name + "-" + view
    for view in ["archive", "collect-app", "display-html", "display-src", "display-text"]
    for name in ["gp", "gprofng"]
]

GPROFNG_FILES = ["bin/{binary_prefix}" + tool for tool in _GPROFNG_TOOLS] + [
    "lib/gprofng",
    "lib/libgprofng.a",
    "lib/libgprofng.la",
]
