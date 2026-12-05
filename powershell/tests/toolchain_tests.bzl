"""PowerShell toolchain hub tests."""

load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load("//core/private:pins_data.bzl", "PINS")
load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")

def _checks():
    cells = PINS["dx_powershell_toolchains"]["cells"].keys()
    return [expect_equal("cells are the host cells", sorted(cells), sorted(HOST_PLATFORMS))]

def powershell_metadata_tests(name, size):
    """Declares the PowerShell toolchain metadata test."""
    starlark_test(
        name = name,
        size = size,
        mode = "load",
        checks = _checks(),
    )
