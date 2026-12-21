"""Configuration that lets Haskell targets resolve the bundled mingw C toolchain on Windows."""

load("//core:platform_key.bzl", "on_windows")

visibility("public")

_FLAG = str(Label("//haskell/private/toolchain:ghc_mingw"))

def ghc_mingw_on_windows():
    """Returns the value for the ghc_mingw attr: True only when the target platform is Windows."""
    return on_windows(True, False)

GHC_MINGW_ATTRS = {
    "ghc_mingw": attr.bool(
        default = True,
        doc = "Resolve the bundled mingw C toolchain; set it to ghc_mingw_on_windows() so other targets keep one configuration.",
    ),
}

def _impl(_settings, attr):
    return {_FLAG: attr.ghc_mingw}

ghc_mingw_transition = transition(
    implementation = _impl,
    inputs = [],
    outputs = [_FLAG],
)
