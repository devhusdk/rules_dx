"""Python runtime ownership gate for the coherent setup keep review."""

load("//core/modules:versions.bzl", _PY = "PYTHON_VERSION")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//python/private:interpreters.bzl", "PLATFORMS")
load("//python/private:pbs_stripped.bzl", "PBS_STRIPPED")

visibility("private")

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
            expect_equal("stripped archives name their release, version and platform", misnamed, []),
            expect_equal("stripped archives cover every interpreter platform", uncovered, []),
            expect_equal("stripped archives exist for one release", len(PBS_STRIPPED), 1),
        ],
    )
