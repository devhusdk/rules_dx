"""Python runtime ownership gate for the coherent setup keep review."""

load("@dx_pins_data//:dx_python.bzl", _PINS = "DATA")
load("//core/modules:versions.bzl", _PY = "PYTHON_VERSION")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//python/private:interpreters.bzl", "PLATFORMS")

visibility("private")

def python_runtime_unit_tests(name):
    """Instantiates the Python runtime ownership keep checks."""
    misnamed = [
        "{}/{}".format(version, triple)
        for version, index in _PINS["stripped"].items()
        for triple, pin in index.items()
        if not pin["archive"].startswith("cpython-{}.".format(version)) or
           not pin["archive"].endswith("+{}-{}-install_only_stripped.tar.gz".format(_PINS["release"], triple)) or
           len(pin["sha256"]) != 64
    ]
    uncovered = [
        "{}/{}".format(version, triple)
        for version in sorted(depset(_PINS["versions"] + [_PY]).to_list())
        for triple in sorted(PLATFORMS)
        if triple not in _PINS["stripped"].get(version, {})
    ]
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal("stripped archives name their release, version and platform", misnamed, []),
            expect_equal("stripped archives cover every interpreter platform", uncovered, []),
        ],
    )
