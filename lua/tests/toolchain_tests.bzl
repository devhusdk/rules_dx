"""LuaLS pin tests."""

load("//core/private:pins_data.bzl", "PINS")
load("//core/private/testing:defs.bzl", "expect_true", "starlark_test")

def _checks():
    pins = PINS["dx_luals"]
    return [
        expect_true("urls name the version", all([pins["version"] in c["urls"][0] for c in pins["cells"].values()])),
    ]

def lua_metadata_tests(name, size):
    """Declares the LuaLS pin test."""
    starlark_test(
        name = name,
        mode = "load",
        checks = _checks(),
        size = size,
    )
