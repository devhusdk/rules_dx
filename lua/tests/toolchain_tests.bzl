"""LuaLS pin tests."""

load("@dx_pins_data//:pins_data.bzl", "PINS")
load("//core/testing:defs.bzl", "expect_true", "load_tests")

visibility("private")

def _checks():
    pins = PINS["dx_luals"]
    return [
        expect_true("urls name the version", all([pins["version"] in c["urls"][0] for c in pins["cells"].values()])),
    ]

lua_metadata_tests = load_tests(_checks)
