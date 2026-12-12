"""Shared cell setting tests."""

load("//core:cells.bzl", "cell_cases", "cell_setting", "compat_cases", "tool_cases", "unknown_cells", "unsupported_constraint")
load("//core:platform_key.bzl", "arch_name", "except_on", "on_os", "on_windows", "only_on", "path_list_separator", "platform_constraints", "platform_cpu", "platform_key", "target_is_macos", "target_is_windows")
load("//core/modules:cuda.bzl", "CUDA_CELLS")
load("//core/modules:platforms.bzl", "CPU_CONSTRAINTS", "HOST_PLATFORMS", "OS_CONSTRAINTS", "PLATFORMS")
load("//core/private:pins_data.bzl", "PINS")
load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")
load("//d/private/toolchain:pins.bzl", "LDC_CELLS")
load("//erlang/private/toolchain:pins.bzl", erlang_cells = "CELLS")
load("//fortran/private/toolchain:pins.bzl", "FORTRAN_CELLS")
load("//haskell/private/toolchain:pins.bzl", haskell_cells = "CELLS")
load("//ocaml/private/toolchain:pins.bzl", "OCAML_CELLS")
load("//php/private/toolchain:cells.bzl", "PHP_CELLS")
load("//qt/private/toolchain:pins.bzl", qt_cells = "CELLS")

_DEFAULT = "//conditions:default"

_PACKAGE = "//core/tests"

_PINNED = {"linux_x86_64": None, "linux_arm64": None}

_ALL_CELLS = {
    "cuda": CUDA_CELLS,
    "d": LDC_CELLS,
    "erlang": erlang_cells,
    "fortran": FORTRAN_CELLS,
    "haskell": haskell_cells,
    "lua": PINS["dx_luals"]["cells"],
    "ocaml": OCAML_CELLS,
    "php": PHP_CELLS,
    "powershell": PINS["dx_powershell_toolchains"]["cells"],
    "qt": qt_cells,
    "ruby": PINS["dx_sorbet"]["cells"],
}

def _noncanonical(cells):
    return sorted([
        "{}:{}".format(language, key)
        for language, pinned in cells.items()
        for key in pinned
        if key not in HOST_PLATFORMS
    ])

def _checks():
    cases = cell_cases(_PACKAGE, _PINNED.keys())
    return [
        expect_equal("one case per cell", sorted([str(key) for key in cases if key != _DEFAULT]), sorted([str(cell_setting(_PACKAGE, cell)) for cell in _PINNED])),
        expect_equal("pinned cells allow the target", [cases[key] for key in cases if key != _DEFAULT], [[] for _ in _PINNED]),
        expect_equal("other cells are incompatible", [str(label) for label in cases[_DEFAULT]], [str(Label("@platforms//:incompatible"))]),
        expect_equal("unsupported default names the language", [str(label) for label in cell_cases(_PACKAGE, _PINNED.keys(), "dart")[_DEFAULT]], [str(Label("@platforms//:incompatible")), str(Label("//core/platforms:dart_unsupported"))]),
        expect_equal("the unsupported value lives in core/platforms", str(unsupported_constraint("php")), str(Label("//core/platforms:php_unsupported"))),
        expect_equal("settings live in the given package", str(cell_setting(_PACKAGE, "linux_arm64")), str(Label("//core/tests:cell_linux_arm64"))),
        expect_equal("unknown cells are reported", unknown_cells(_PINNED, ["linux_x86_64", "linux_riscv64"]), ["linux_riscv64"]),
        expect_equal("a setting replaces the cell setting", sorted([str(key) for key in cell_cases(_PACKAGE, _PINNED.keys(), None, {"linux_arm64": Label("//core/tests:other")}) if key != _DEFAULT]), sorted([str(Label("//core/tests:cell_linux_x86_64")), str(Label("//core/tests:other"))])),
        expect_equal("every toolchain cell key is os_cpu with the canonical words", _noncanonical(_ALL_CELLS), []),
        expect_equal("the key check rejects vendor spellings", _noncanonical({"x": {"linux_amd64": 1, "osx_arm64": 1, "linux_x64": 1, "macos_arm64": 1}}), ["x:linux_amd64", "x:linux_x64", "x:osx_arm64"]),
        expect_equal("no cells is always incompatible", list(cell_cases(_PACKAGE, []).keys()), [_DEFAULT]),
        expect_equal("compat cases accept the given settings", {key: [str(label) for label in value] for key, value in compat_cases(["//a:s"], "ocaml").items()}, {"//a:s": [], _DEFAULT: [str(Label("@platforms//:incompatible")), str(Label("//core/platforms:ocaml_unsupported"))]}),
        expect_equal("tool cases name the tool on the given settings and the fallback elsewhere", tool_cases(["//a:s", "//a:t"], "//tool", "//none"), {"//a:s": "//tool", "//a:t": "//tool", _DEFAULT: "//none"}),
        expect_equal("a platform key splits at the first underscore", platform_key("windows_x86_64"), ("windows", "x86_64")),
        expect_equal("arm64 names the aarch64 constraint", platform_constraints("macos_arm64"), ["@platforms//os:macos", "@platforms//cpu:aarch64"]),
        expect_equal("non-host keys name their constraints", platform_constraints("android_arm64"), ["@platforms//os:android", "@platforms//cpu:aarch64"]),
        expect_equal("a platform key names its cpu", [platform_cpu("macos_arm64"), platform_cpu("windows_x86_64")], ["aarch64", "x86_64"]),
        expect_equal("every host key is its table os and cpu", [k for k in HOST_PLATFORMS if platform_key(k) != (PLATFORMS[k]["os"], PLATFORMS[k]["cpu"]) or k != "_".join(platform_key(k))], []),
        expect_equal("on_windows selects the windows value and falls back to the other", str(on_windows([".exe"], [])), str(select({Label("@platforms//os:windows"): [".exe"], "//conditions:default": []}))),
        expect_equal("only_on is empty under each setting and incompatible elsewhere", str(only_on(["//a:b", "//a:c"])), str(select({"//a:b": [], "//a:c": [], "//conditions:default": [Label("@platforms//:incompatible")]}))),
        expect_equal("except_on is incompatible under each setting and empty elsewhere", str(except_on(["//a:b", "//a:c"])), str(select({"//a:b": [Label("@platforms//:incompatible")], "//a:c": [Label("@platforms//:incompatible")], "//conditions:default": []}))),
        expect_equal("on_os selects each named os and falls back to the default", str(on_os([1], windows = [2], macos = [3], linux = [4])), str(select({"//conditions:default": [1], Label("@platforms//os:windows"): [2], Label("@platforms//os:macos"): [3], Label("@platforms//os:linux"): [4]}))),
        expect_equal("on_os leaves unnamed oses to the default", str(on_os([1], macos = [3])), str(select({"//conditions:default": [1], Label("@platforms//os:macos"): [3]}))),
        expect_equal("target_is_windows reads the windows attr", [target_is_windows(_fake_ctx("_windows_os", held)) for held in [True, False]], [True, False]),
        expect_equal("path_list_separator is semicolon on windows and colon elsewhere", [path_list_separator(windows) for windows in [True, False]], [";", ":"]),
        expect_equal("arch_name maps aarch64 to arm64 and spells x86_64 as given", [arch_name("aarch64"), arch_name("x86_64"), arch_name("x86_64", "amd64"), arch_name("riscv64")], ["arm64", "x86_64", "amd64", ""]),
        expect_equal("target_is_macos reads the macos attr", [target_is_macos(_fake_ctx("_macos", held)) for held in [True, False]], [True, False]),
        expect_equal("host constraints come from the os and cpu tables", {k: platform_constraints(k) for k in HOST_PLATFORMS}, {k: OS_CONSTRAINTS[PLATFORMS[k]["os"]] + [CPU_CONSTRAINTS[PLATFORMS[k]["cpu"]]] for k in HOST_PLATFORMS}),
    ]

def _fake_ctx(attr_name, held):
    """Returns a ctx stand-in whose named constraint attr is held or not."""
    value = struct()
    return struct(
        attr = struct(**{attr_name: {platform_common.ConstraintValueInfo: value}}),
        target_platform_has_constraint = lambda constraint: held and constraint == value,
    )

def cells_tests(name):
    """Declares the shared cell setting test."""
    starlark_test(
        name = name,
        mode = "load",
        checks = _checks(),
    )
