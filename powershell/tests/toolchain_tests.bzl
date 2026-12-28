"""PowerShell toolchain hub tests."""

load("@dx_pins_data//:pins_data.bzl", "PINS")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")

visibility("private")

def _checks():
    cells = PINS["dx_powershell_toolchains"]["cells"].keys()
    return [expect_equal("cells are the host cells", sorted(cells), sorted(HOST_PLATFORMS))]

powershell_metadata_tests = load_tests(_checks)
