"""Erlang toolchain pin, launcher and cell tests."""

load("//core:cells.bzl", "cell_cases", "cell_setting", "unknown_cells")
load("//core/testing:defs.bzl", "expect_contains", "expect_equal", "expect_false", "expect_true", "starlark_test")
load("//erlang/private/toolchain:archives.bzl", "CLOSURE_DIR", "RESTORE_VARIABLE", "WINDOWS_DROPPED_PATHS", "decode_otp", "dropped_application", "erl_script", "erts_mismatch_message", "is_windows_cell", "nif_include_dir")
load("//erlang/private/toolchain:pins.bzl", "CELLS", "DIALYZER_PLT_APPS", "DIALYZER_PLT_CORE", "ELVIS_CORE_VERSION", "ELVIS_VERSION", "ERTS_VERSION")
load("//erlang/private/toolchain:repos.bzl", "hub_build", "nif_compatible_cases", "nif_header_cases", "otp_pin")

_SOURCE = "#" + """!/bin/sh
ROOTDIR=%FINAL_ROOTDIR%
export PROGNAME
exec "$BINDIR/erlexec" ${1+"$@"}
"""

def _checks():
    script = erl_script(_SOURCE, CLOSURE_DIR)
    plain = erl_script(_SOURCE, None)
    cell = CELLS["linux_x86_64"]
    arm = CELLS["linux_arm64"]
    packages = [package.package for package in cell.runtime]
    debs = [package for name in CELLS for package in CELLS[name].runtime]
    arm_paths = [path for package in arm.runtime for path in package.libraries.values()]
    return [
        expect_equal("only the windows cells are windows", sorted([name for name in CELLS if is_windows_cell(decode_otp(otp_pin(name)))]), ["windows_arm64", "windows_x86_64"]),
        expect_equal("the OTP rule gets each cell's archive", [name for name, cell in CELLS.items() if [getattr(decode_otp(otp_pin(name)), field) for field in ["sha256", "strip_prefix", "urls"]] != [cell.sha256, cell.strip_prefix, cell.urls]], []),
        expect_equal("the OTP rule gets each cell's closure", {name: [package.sha256 for package in decode_otp(otp_pin(name)).runtime] for name in CELLS}, {name: [package.sha256 for package in cell.runtime] for name, cell in CELLS.items()}),
        expect_equal("windows cells share one archive", CELLS["windows_arm64"].urls, CELLS["windows_x86_64"].urls),
        expect_true("windows ships a zip", CELLS["windows_x86_64"].urls[0].endswith(".zip")),
        expect_equal("windows keeps the runtime tree", [path for path in ["bin", "erts-" + ERTS_VERSION, "lib", "releases"] if path in WINDOWS_DROPPED_PATHS], []),
        expect_equal("arm64 ships the same packages", [package.package for package in arm.runtime], packages),
        expect_equal("arm64 libraries are aarch64", [path for path in arm_paths if "/aarch64-linux-gnu/" not in path], []),
        expect_equal("arm64 debs are arm64", [package.deb for package in arm.runtime if not package.deb.endswith("_arm64.deb")], []),
        expect_equal("macOS needs no closure", CELLS["macos_arm64"].runtime, []),
        expect_equal("every library ships a license", [package.deb for package in debs if package.libraries and package.license == ""], []),
        expect_true("rootdir is relocatable", "/nonexistent" in script and "%FINAL_ROOTDIR%" not in script),
        expect_contains("closure joins the loader path", script, 'LD_LIBRARY_PATH="$ROOTDIR/dx_closure/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"'),
        expect_contains("caller path is saved", script, RESTORE_VARIABLE + '="${LD_LIBRARY_PATH-}"'),
        expect_contains("emulator restores the caller path", script, "exec \"$BINDIR/erlexec\" -eval 'case os:getenv(\"" + RESTORE_VARIABLE + "\")"),
        expect_contains("restore clears an empty path", script, 'os:unsetenv("LD_LIBRARY_PATH")'),
        expect_false("launcher keeps no plain exec", 'exec "$BINDIR/erlexec" ${1' in script),
        expect_true("no closure keeps the plain exec", 'exec "$BINDIR/erlexec" ${1+"$@"}' in plain),
        expect_false("no closure leaves the loader path", "LD_LIBRARY_PATH" in plain),
        expect_true("no closure is still relocatable", "/nonexistent" in plain and "%FINAL_ROOTDIR%" not in plain),
        expect_equal("elvis and elvis_core move together", ELVIS_VERSION, ELVIS_CORE_VERSION),
        expect_equal("dialyzer PLT apps are shipped", [app for app in DIALYZER_PLT_CORE + DIALYZER_PLT_APPS if dropped_application(app + "-1.0")], []),
        expect_equal("dialyzer PLT apps are listed once", len(DIALYZER_PLT_CORE + DIALYZER_PLT_APPS), len(depset(DIALYZER_PLT_CORE + DIALYZER_PLT_APPS).to_list())),
        expect_equal("nif headers cover every cell", sorted([key.rpartition("cell_")[2] for key in nif_header_cases(CELLS.keys()) if "cell_" in key]), sorted(CELLS.keys())),
        expect_equal("nif headers resolve to the cell repo", nif_header_cases(["linux_x86_64"])["@rules_dx//erlang/private/toolchain:cell_linux_x86_64"], ["@dx_erlang_toolchains__linux_x86_64//:erl_nif"]),
        expect_equal("nif headers default to nothing", nif_header_cases(CELLS.keys())["//conditions:default"], []),
        expect_equal("nif default is incompatible", nif_compatible_cases(CELLS.keys())["//conditions:default"], ["@platforms//:incompatible"]),
        expect_equal("nif include follows erts", nif_include_dir(ERTS_VERSION), "erts-" + ERTS_VERSION + "/include"),
        expect_contains("erts mismatch names expected", erts_mismatch_message("1.2", ["erts-3.4"], "9.9"), "erts-1.2"),
        expect_contains("erts mismatch names found", erts_mismatch_message("1.2", ["erts-3.4"], "9.9"), "erts-3.4"),
        expect_contains("erts mismatch handles none", erts_mismatch_message("1.2", [], "9.9"), "found: none"),
        expect_equal("the hub holds only erl_nif", hub_build().count("toolchain("), 0),
        expect_true("wx is dropped", dropped_application("wx-2.5")),
        expect_false("crypto is kept", dropped_application("crypto-5.6")),
        expect_false("prefix is not enough", dropped_application("wxwidgets-1.0")),
    ]

def erlang_metadata_tests(name, size):
    """Declares the Erlang toolchain metadata test."""
    starlark_test(
        name = name,
        mode = "load",
        checks = _checks(),
        size = size,
    )

_DEFAULT = "//conditions:default"

_PACKAGE = "//erlang/private/toolchain"

def _cell_checks():
    cases = cell_cases(_PACKAGE, CELLS.keys(), "erlang")
    return [
        expect_equal("one case per cell", sorted([str(key) for key in cases if key != _DEFAULT]), sorted([str(cell_setting(_PACKAGE, cell)) for cell in CELLS])),
        expect_equal("pinned cells allow the target", [cases[key] for key in cases if key != _DEFAULT], [[] for _ in CELLS]),
        expect_equal("other cells are incompatible", [str(label) for label in cases[_DEFAULT]], [str(Label("@platforms//:incompatible")), str(Label("//core/platforms:erlang_unsupported"))]),
        expect_equal("settings live in the toolchain package", str(cell_setting(_PACKAGE, "linux_arm64")), str(Label("//erlang/private/toolchain:cell_linux_arm64"))),
        expect_equal("unknown cells are reported", unknown_cells(CELLS, ["linux_x86_64", "linux_riscv64"]), ["linux_riscv64"]),
        expect_equal("no cells is always incompatible", list(cell_cases(_PACKAGE, [], "erlang").keys()), [_DEFAULT]),
    ]

def erlang_cell_tests(name, size):
    """Declares the OTP cell setting test."""
    starlark_test(
        name = name,
        mode = "load",
        checks = _cell_checks(),
        size = size,
    )
