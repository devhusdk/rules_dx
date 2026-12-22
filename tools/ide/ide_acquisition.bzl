"""Shared IDE acquisition test macro."""

load("//core:native_test.bzl", "native_test")

visibility(["//..."])

def ide_acquisition_test(name, binary, expected, version_args = None, binary_two = None, expected_two = None, version_args_two = None, size = "small", timeout = "short", **kwargs):
    """Declares a test that runs binary, and binary_two if given, through the shared checker and finds the expected word in each output."""
    if " " in expected:
        fail("ide_acquisition_test: expected must be one word")
    env = {
        "DX_IDE_ARGS": " ".join(version_args or []),
        "DX_IDE_BIN": "$(rootpath %s)" % binary,
        "DX_IDE_EXPECTED": expected,
    }
    data = [binary]
    if binary_two != None:
        if expected_two == None:
            fail("ide_acquisition_test: expected_two is required with binary_two")
        env["DX_IDE_ARGS_TWO"] = " ".join(version_args_two or [])
        env["DX_IDE_BIN_TWO"] = "$(rootpath %s)" % binary_two
        env["DX_IDE_EXPECTED_TWO"] = expected_two
        data.append(binary_two)
    native_test(
        name = name,
        src = Label("//tools/ide:ide_acquisition_check"),
        data = data,
        env = env,
        size = size,
        timeout = timeout,
        **kwargs,
    )
