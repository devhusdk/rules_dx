"""Python runtime ownership gate for the coherent setup keep review."""

load("//core/modules:python.bzl", _MOD_ASPECT_PY = "RULES_PY_VERSION", _MOD_PY_VERSION = "PYTHON_VERSION", _MOD_RULES_PY = "RULES_PYTHON_VERSION")
load("//core/modules:versions.bzl", _ASPECT_PY = "RULES_PY_VERSION", _PY = "PYTHON_VERSION", _RULES_PY = "RULES_PYTHON_VERSION")
load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")
load("//python/private:interpreters.bzl", "PLATFORMS")
load("//python/private:pbs_stripped.bzl", "PBS_STRIPPED")

def python_runtime_unit_tests(name):
    """Instantiates the Python runtime ownership keep checks."""
    misnamed = [
        "{} {}".format(release, key)
        for release, index in PBS_STRIPPED.items()
        for key, (filename, sha256) in index.items()
        if not filename.startswith("cpython-{}.".format(key.split("/")[0])) or
           not filename.endswith("+{}-{}-install_only_stripped.tar.gz".format(release, key.split("/")[1])) or
           len(sha256) != 64
    ]
    uncovered = [
        "{} {}/{}".format(release, _PY, triple)
        for release, index in PBS_STRIPPED.items()
        for triple in sorted(PLATFORMS)
        if "{}/{}".format(_PY, triple) not in index
    ]
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "python module follows canonical aspect pin",
                _MOD_ASPECT_PY,
                _ASPECT_PY,
            ),
            expect_equal(
                "python module follows canonical rules pin",
                _MOD_RULES_PY,
                _RULES_PY,
            ),
            expect_equal(
                "python module follows canonical interpreter",
                _MOD_PY_VERSION,
                _PY,
            ),
            expect_equal("stripped archives name their release, version and platform", misnamed, []),
            expect_equal("stripped archives cover every interpreter platform", uncovered, []),
            expect_equal("stripped archives exist for one release", len(PBS_STRIPPED), 1),
        ],
    )
