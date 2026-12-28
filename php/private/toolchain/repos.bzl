"""PHP runtime repository names and the BUILD files of the PHP, Composer and PHPUnit repositories."""

visibility(["//php/tests"])

HUB_NAME = "dx_php_toolchains"

VERSION_FILE = "DX_PHP_VERSION"

_RUNTIME_BUILD = """load("{php_bzl}", "php_toolchain")

package(default_visibility = ["//visibility:public"])

exports_files(["{interpreter}", "{version_file}"])

php_toolchain(
    name = "toolchain",
    interpreter = "{interpreter}",
    version = "{version}",
)
"""

def runtime_build(version, interpreter = "php"):
    """Returns the BUILD file of one runtime repository."""
    return _RUNTIME_BUILD.format(
        interpreter = interpreter,
        php_bzl = str(Label("//php/private/toolchain:php.bzl")),
        version = version,
        version_file = VERSION_FILE,
    )

def runtime_repository_name(cell):
    """Returns the repository name one cell's runtime is acquired into."""
    return HUB_NAME + "__" + cell

SOURCES_BUILD = """package(default_visibility = ["//visibility:public"])

filegroup(
    name = "files",
    srcs = glob(["src/**", "config/**", "rules.neon"], allow_empty = True),
)
"""

def fuzz_build(marker):
    """Returns the BUILD file of one library of the fuzzer, whose classes lie beside marker."""
    return """package(default_visibility = ["//visibility:public"])

exports_files([{marker}])

filegroup(
    name = "files",
    srcs = glob(["src/**", "lib/**", "resources/**"], allow_empty = True),
)
""".format(marker = repr(marker))

def phar_build(file):
    """Returns the BUILD file that exports one downloaded phar."""
    return 'package(default_visibility = ["//visibility:public"])\n\nexports_files([{}])\n'.format(repr(file))
