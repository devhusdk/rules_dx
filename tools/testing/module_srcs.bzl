"""The files of a package that a nested rules_dx consumer reads."""

visibility(["//..."])

MODULE_SRCS_EXCLUDE = [
    "**/*_test.*",
    "**/*_tests.*",
    "**/fixtures/**",
    "**/testdata/**",
    "**/tests/**",
]

_TEST_DIRS = [
    "fixtures",
    "testdata",
    "tests",
]

UNSHIPPED_PACKAGES = [
    ".bcr/**",
    ".dx/**",
    "bazel-*/**",
    "**/*_test/**",
    "**/*fixture/**",
] + ["**/{}/**".format(name) for name in _TEST_DIRS]

def _in_test_dir():
    return [part for part in native.package_name().split("/") if part in _TEST_DIRS]

def _subpackage_srcs():
    if _in_test_dir():
        return []
    package = native.package_name()
    return [
        "//{}:module_srcs".format(package + "/" + sub if package else sub)
        for sub in native.subpackages(include = ["**"], exclude = UNSHIPPED_PACKAGES, allow_empty = True)
    ]

def module_srcs_glob():
    """Returns the package's files minus MODULE_SRCS_EXCLUDE, keeping the BUILD file, every .bzl file it can load and patches named like tests; a test package keeps only its BUILD file, .bzl files and Cargo.toml."""
    starlark = native.glob(["BUILD.bazel", "**/*.bzl"], allow_empty = True)
    if _in_test_dir():
        return starlark + native.glob(["Cargo.toml"], allow_empty = True)
    return starlark + native.glob(
        ["**"],
        exclude = MODULE_SRCS_EXCLUDE + ["BUILD.bazel", "**/*.bzl", "**/*.patch"],
        allow_empty = True,
    ) + native.glob(
        ["**/*.patch"],
        exclude = ["**/{}/**".format(name) for name in _TEST_DIRS],
        allow_empty = True,
    )

def wildcard_shadow_error(package, rule):
    """Returns why rule, the package's target named all or None, breaks the package's :all wildcard, or an empty string."""
    if not rule:
        return ""
    return "//{0}:all is a {1} named all, so building or testing //{0}:all skips every other target of the package; rename it".format(package, rule["kind"])

def module_srcs(name, srcs = None):
    """Declares the files a nested consumer reads from this package: srcs, module_srcs_glob() by default, plus the module_srcs of every direct subpackage outside tests and fixtures; fails when a target declared before it hides the package's :all wildcard."""
    error = wildcard_shadow_error(native.package_name(), native.existing_rule("all"))
    if error:
        fail(error)
    native.filegroup(
        name = name,
        srcs = (module_srcs_glob() if srcs == None else srcs) + _subpackage_srcs(),
        testonly = False,
        visibility = ["//:__subpackages__"],
    )
