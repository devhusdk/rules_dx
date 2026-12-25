"""The table of the binaries that hold one dx subcommand: every DX_SUBCOMMANDS entry and starlark_api."""

load("//cli/prebuilt:tools.bzl", "DX_SUBCOMMANDS")

visibility("private")

_BINARIES = DX_SUBCOMMANDS | {"starlark_api": "//tools/docs/starlark:starlark_api"}

_UNKNOWN_FLAG = "--dx-unknown-flag"

_ARGS = {"release_tree": [".", _UNKNOWN_FLAG]}

_STDERR = {
    "android_ops": "usage: android_ops",
    "api_spec_preflight": "--dx-unknown-flag needs a value",
    "appimage_packer": "expected at least 10 arguments, got 1",
    "apple_ops": "usage: apple_ops",
    "archiver": "usage: archiver",
    "cloudflare_verify": "usage: cloudflare_verify",
    "collect_native": "dx coverage collector: ",
    "compile_check": "usage: LOG STATUS",
    "csharp_lock": "--dotnet is missing",
    "dart_lock": "--dart is missing",
    "deploy_tool": "deploy_tool: DX_DEPLOY_CONFIG not set",
    "haskell_lock": "--cabal is missing",
    "hasher": "usage: hasher",
    "java_lock": "--java is missing",
    "npm_packer": "usage: npm_pack",
    "oapi_codegen": "usage: dx oapi_codegen",
    "php_lock": "--php-version is missing",
    "qt_rust_bridge": "usage: dx qt_rust_bridge",
    "release_tool": "usage: release_tool",
    "size_checker": "usage: size_checker",
    "swift_lock": "--swift is missing",
}

_UNIX_ONLY = ["apple_ops"]

def _test_inputs(names):
    """Returns the data and env of a test that runs the binaries of names."""
    unknown = [name for name in _ARGS.keys() + _STDERR.keys() + _UNIX_ONLY if name not in _BINARIES]
    if unknown:
        fail("no dx subcommand is named " + ", ".join(unknown))
    return struct(
        data = [_BINARIES[name] for name in names],
        env = {"DX_SUBCOMMAND_CASES": json.encode([
            {
                "args": _ARGS.get(name, [_UNKNOWN_FLAG]),
                "binary": "$(rootpath {})".format(_BINARIES[name]),
                "name": name,
                "stderr": _STDERR.get(name, _UNKNOWN_FLAG),
            }
            for name in names
        ])},
    )

SUBCOMMANDS = _test_inputs([name for name in _BINARIES if name not in _UNIX_ONLY])

UNIX_SUBCOMMANDS = _test_inputs(_UNIX_ONLY)
