"""The sdist build helper leaves Bazel placeholders for the compiler wrapper to substitute."""

import importlib.util
import os
import shlex
from collections.abc import Callable
from pathlib import Path
from typing import cast

SDKROOT = "__BAZEL_XCODE_SDKROOT__"


def helper_function(name: str) -> Callable[[str], str]:
    """Return the underscore-prefixed function called name from the helper named by BUILD_HELPER.

    Parameters
    ----------
    name : str
        The function name without its leading underscore.

    Returns
    -------
    Callable[[str], str]
        The helper's private function.

    """
    spec = importlib.util.spec_from_file_location(
        "build_helper", Path(os.environ["BUILD_HELPER"]).absolute()
    )
    assert spec is not None
    assert spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return cast("Callable[[str], str]", getattr(module, f"_{name}"))


def main() -> None:
    """Check placeholder and relative sysroots in both flag spellings."""
    absolutize = helper_function("absolutize_sysroot_flags")
    relative = str(Path("external/sdk").absolute())
    cases = [
        (f"-isysroot {SDKROOT} -O0", ["-isysroot", SDKROOT, "-O0"]),
        (f"--sysroot={SDKROOT}", [f"--sysroot={SDKROOT}"]),
        ("-isysroot external/sdk", ["-isysroot", relative]),
        ("--sysroot=external/sdk", [f"--sysroot={relative}"]),
    ]
    for flags, expected in cases:
        actual = shlex.split(absolutize(flags))
        assert actual == expected, (flags, actual)


if __name__ == "__main__":
    main()
