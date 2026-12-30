"""One test per binary that holds one dx subcommand."""

load("//cli/prebuilt:tools.bzl", "SUBCOMMAND_BINARIES")
load("//core:native_test.bzl", "native_test")

visibility("private")

_UNKNOWN_FLAG = "--dx-unknown-flag"

_ARGS = {"release_tree": [".", _UNKNOWN_FLAG]}

_STDERR = {
    "android_ops": "usage: android_ops",
    "api_spec_preflight": "--dx-unknown-flag needs a value",
    "appimage_packer": "expected at least 10 arguments, got 1",
    "apple_ops": "usage: apple_ops",
    "archiver": "usage: archiver",
    "cargo_run": "usage: cargo_run",
    "cloudflare_verify": "usage: cloudflare_verify",
    "collect_native": "dx coverage collector: ",
    "compile_check": "usage: LOG STATUS",
    "csharp_import": "--dotnet is missing",
    "csharp_lock": "--dotnet is missing",
    "dart_lock": "--dart is missing",
    "elixir_import": "--elixir is missing",
    "elixir_lock": "--mix is missing",
    "deploy_tool": "deploy_tool: DX_DEPLOY_CONFIG not set",
    "haskell_cabal_paths": "usage: haskell_cabal_paths",
    "haskell_lock": "--cabal is missing",
    "haskell_import": "--ghc-version is missing",
    "hasher": "usage: hasher",
    "java_import": "--gradle-wrapper is missing",
    "java_lock": "--java is missing",
    "javascript_import": "--node is missing",
    "julia_lock": "--julia is missing",
    "lua_import": "--lua is missing",
    "npm_packer": "usage: npm_pack",
    "oapi_codegen": "usage: dx oapi_codegen",
    "ocaml_import": "--dune is missing",
    "ocaml_lock": "--opam is missing",
    "perl_import": "--perl is missing",
    "php_lock": "--php-version is missing",
    "python_import": "--driver is missing",
    "qt_rust_bridge": "usage: dx qt_rust_bridge",
    "release_tool": "usage: release_tool",
    "ruby_import": "--ruby is missing",
    "size_checker": "usage: size_checker",
    "swift_import": "--swift is missing",
    "swift_lock": "--swift is missing",
}

def subcommand_tests(name, check):
    """Declares `<subcommand>_<name>` for each of SUBCOMMAND_BINARIES: `check` runs the binary with its _ARGS and wants its _STDERR."""
    unknown = [subcommand for subcommand in _ARGS.keys() + _STDERR.keys() if subcommand not in SUBCOMMAND_BINARIES]
    if unknown:
        fail("no dx subcommand is named " + ", ".join(unknown))
    for subcommand, binary in SUBCOMMAND_BINARIES.items():
        native_test(
            name = "{}_{}".format(subcommand, name),
            size = "small",
            src = check,
            data = [binary],
            env = {
                "DX_SUBCOMMAND": subcommand,
                "DX_SUBCOMMAND_ARGS": "\n".join(_ARGS.get(subcommand, [_UNKNOWN_FLAG])),
                "DX_SUBCOMMAND_BINARY": "$(rootpath {})".format(binary),
                "DX_SUBCOMMAND_STDERR": _STDERR.get(subcommand, _UNKNOWN_FLAG),
            },
        )
