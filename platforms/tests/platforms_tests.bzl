"""Unit and analysis tests for platform names, platform_select and the platforms list of a wrapper."""

load("@dx_platforms//:host.bzl", "HOST")
load("//core:platform.bzl", "PLATFORM_LABELS", "moved_platform", "wasm_error")
load("//core:platform_support.bzl", "lang_cells")
load("//core/modules:platforms.bzl", TABLE = "PLATFORMS")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//platforms:defs.bzl", "PLATFORM_NAMES", "platform_select")
load("//platforms/private:names.bzl", "full_name", "host_name", "platforms_error")
load("//platforms/private:select.bzl", "os_label", "resolve")
load("//platforms/private:target.bzl", "move_error", "platforms_kwargs")
load(":subject.bzl", "moved_subject", "platform_subject")

visibility("private")

def names_unit_tests(name, size):
    """Checks host names, full names and platforms list errors."""
    starlark_test(
        name = name,
        size = size,
        mode = "unit",
        checks = [
            expect_equal("platform names are the platform table", PLATFORM_NAMES, sorted(TABLE.keys())),
            expect_equal("linux amd64 host", host_name("Linux", "amd64"), "linux_x86_64"),
            expect_equal("linux aarch64 host", host_name("linux", "aarch64"), "linux_arm64"),
            expect_equal("macos arm host", host_name("Mac OS X", "aarch64"), "macos_arm64"),
            expect_equal("macos intel host", host_name("Mac OS X", "x86_64"), "macos_x86_64"),
            expect_equal("windows host", host_name("Windows 11", "amd64"), "windows_x86_64"),
            expect_equal("windows arm host", host_name("Windows 11", "aarch64"), "windows_arm64"),
            expect_equal("unknown host", host_name("freebsd", "amd64"), ""),
            expect_equal("full name is itself", full_name("ios_sim_arm64", []), "ios_sim_arm64"),
            expect_equal("os name takes its default", [full_name(os, []) for os in ["android", "ios", "linux", "macos", "web", "windows"]], [
                "android_arm64",
                "ios_arm64",
                "linux_x86_64",
                "macos_arm64",
                "web_wasm32",
                "windows_x86_64",
            ]),
            expect_equal("os name takes its listed name", full_name("ios", ["ios", "macos_arm64", "ios_sim_arm64"]), "ios_sim_arm64"),
            expect_equal("full names are valid", platforms_error(["ios_arm64", "ios_sim_arm64"]), ""),
            expect_equal("an os name is valid", platforms_error(["android"]), ""),
            expect_equal("labels are valid", platforms_error([":mine", "//a:b", Label("//platforms:linux_x86_64")]), ""),
            expect_equal("duplicate entry", platforms_error(["linux_arm64", "linux_arm64"]), "platforms lists linux_arm64 twice"),
            expect_equal(
                "unknown entry",
                platforms_error(["linux_amd64"]).startswith("unknown platform linux_amd64: use one of android, android_arm32, android_arm64,"),
                True,
            ),
        ],
    )

def select_unit_tests(name, size):
    """Checks which platform_select key wins for each name."""
    resolved = resolve({"apple": "a", "default": "d", "ios": "i", "ios_sim_arm64": "s", "windows": "w"})
    wasm = resolve({"wasm": "wasm", "web": "web"})
    web_names = resolve({"web": "os", "web_wasm32": "full"})
    starlark_test(
        name = name,
        size = size,
        mode = "unit",
        checks = [
            expect_equal("full name keys", resolved.names, {"ios_sim_arm64": "s"}),
            expect_equal("os beats group", resolved.oses["ios"], "i"),
            expect_equal("group covers macos", resolved.oses["macos"], "a"),
            expect_equal("os key", resolved.oses["windows"], "w"),
            expect_equal("default is left to select", "linux" in resolved.oses, False),
            expect_equal("web os beats wasm group", wasm.oses["web"], "web"),
            expect_equal("wasm group covers wasip1", wasm.oses["wasip1"], "wasm"),
            expect_equal("a full name with the constraints of its os drops the os arm", [web_names.names, web_names.oses], [{"web_wasm32": "full"}, {}]),
            expect_equal("an os arm stays for the platforms without a name", resolve({"linux": "os", "linux_arm64": "arm64", "linux_x86_64": "x86_64"}).oses, {"linux": "os"}),
            expect_equal("posix group", sorted(resolve({"posix": 1}).oses.keys()), ["android", "ios", "linux", "macos"]),
            expect_equal("os arm label", str(os_label("linux")).endswith("//platforms:os_linux"), True),
        ],
    )

def move_unit_tests(name, size):
    """Checks which platforms lists a target takes and when it stays on the current platform."""
    own = str(Label("//tools/platforms:linux_riscv64"))
    moving = struct(platforms = [own], platforms_move_to = own)
    wasi = [str(PLATFORM_LABELS["wasip1_wasm32"])]
    web = [str(PLATFORM_LABELS["web_wasm32"])]
    starlark_test(
        name = name,
        size = size,
        mode = "unit",
        checks = [
            expect_equal("names, os names and labels are valid", move_error(["web", "linux_arm64", own]), ""),
            expect_equal("a string is not a list", move_error("linux"), "platforms takes a list of platform names, not a string"),
            expect_equal("a select is not a list", move_error(select({"//conditions:default": ["linux"]})), "platforms takes a list of platform names, not a select"),
            expect_equal("a list error is reported", move_error(["web", "web"]), "platforms lists web twice"),
            expect_equal(
                "a name without a platform to build for is an error",
                move_error(["android_arm32"]),
                "rules_dx cannot build for android_arm32: use one of " + ", ".join(sorted(PLATFORM_LABELS)),
            ),
            expect_equal("no platforms set nothing", [platforms_kwargs(None), platforms_kwargs([])], [{}, {}]),
            expect_equal("names stay as written", platforms_kwargs(["linux", "web_wasm32"])["platforms"], ["linux", "web_wasm32"]),
            expect_equal("an own platform is its label", platforms_kwargs([own]), {"platforms": [own], "platforms_move_to": own}),
            expect_equal("a relative label resolves in the calling package", platforms_kwargs([":mine"])["platforms"], [str(Label("//platforms/tests:mine"))]),
            expect_equal("a target without platforms stays", moved_platform(struct(platforms = [], platforms_move_to = ""), [own]), []),
            expect_equal("a rule without the attributes stays", moved_platform(struct(), [own]), []),
            expect_equal("a target on its own platform stays", moved_platform(moving, [Label(own)]), []),
            expect_equal("a target on another platform moves", moved_platform(moving, [Label("//platforms:linux_x86_64")]), [own]),
            expect_equal("a language without WebAssembly rejects WASI", wasm_error(struct(name = "tool", _wasm = False), wasi), "tool: rules_dx has no WebAssembly toolchain for this rule, so it cannot build for wasip1_wasm32; platforms/README.md lists what builds WebAssembly"),
            expect_equal("a rule that does not say it builds WebAssembly rejects the browser", wasm_error(struct(name = "tool"), web).endswith("cannot build for web_wasm32; platforms/README.md lists what builds WebAssembly"), True),
            expect_equal("a language with WebAssembly builds both", [wasm_error(struct(name = "tool", _wasm = True), moved) for moved in [wasi, web]], ["", ""]),
            expect_equal("a language without WebAssembly stays or builds for another platform", [wasm_error(struct(name = "tool", _wasm = False), moved) for moved in [[], [own]]], ["", ""]),
        ],
    )

_SELECT = {
    "android": "android",
    "wasm": "wasm",
    "web": "web",
    "web_wasm32": "web_wasm32",
    "default": "host",
}

def _builds_android():
    """Whether the host has the NDK cc toolchain that analyzing an android target needs."""
    return HOST in lang_cells("android")

def move_analysis_tests(name, size):
    """Builds wrappers with a platforms list and reads the platform_select value of their upstream."""
    own = str(Label("//tools/platforms:linux_riscv64"))
    cases = [
        ("listed_name", ["windows_x86_64", "macos_arm64", "macos_x86_64", "linux_arm64", "linux_x86_64", "windows_arm64"], _SELECT, "host"),
        ("os_only", ["linux", "macos", "windows"], _SELECT, "host"),
        ("own", [own], {"default": "host", "linux": "own", "linux_arm64": "host", "linux_x86_64": "host"}, "own"),
        ("stay", None, _SELECT, "host"),
        ("wasi", ["wasip1_wasm32"], _SELECT, "wasm"),
        ("web", ["web_wasm32"], _SELECT, "web_wasm32"),
        ("web_os", ["web"], _SELECT, "web_wasm32"),
    ] + ([("android", ["android"], _SELECT, "android")] if _builds_android() else [])
    for case, platforms, branches, _value in cases:
        moved_subject(name = "{}_{}".format(name, case), platforms = platforms, value = platform_select(branches))
    _value_test(name, size, {case: value for case, _platforms, _branches, value in cases})

def _value_test(name, size, values):
    """Checks the value field of the subject of each case."""
    observations = []
    for case, value in sorted(values.items()):
        label = "//platforms/tests:{}_{}".format(name, case)
        observations += [
            "subject " + label,
            "field value=" + value,
        ]
    starlark_test(
        name = name,
        size = size,
        mode = "analysis",
        subjects = [":{}_{}".format(name, case) for case in values],
        expected_observations = "\n".join(observations),
    )

def select_analysis_tests(name, size):
    """Resolves platform_select on a linux platform rules_dx has no name for and on a named one."""
    riscv = str(Label("//tools/platforms:linux_riscv64"))
    linux = str(Label("//platforms:linux_x86_64"))
    cases = [
        ("riscv_no_default", riscv, {"linux": "linux", "windows": "windows"}, "linux"),
        ("riscv_default", riscv, {"default": "default", "linux": "linux"}, "linux"),
        ("riscv_group", riscv, {"posix": "posix", "wasm": "wasm"}, "posix"),
        ("full_name_beats_os", linux, {"default": "default", "linux": "linux", "linux_x86_64": "x86_64"}, "x86_64"),
        ("ios_device", str(Label("//platforms:ios_arm64")), {"default": "default", "ios_arm64": "device", "ios_sim_arm64": "simulator"}, "device"),
        ("ios_simulator", str(Label("//platforms:ios_sim_arm64")), {"default": "default", "ios_arm64": "device", "ios_sim_arm64": "simulator"}, "simulator"),
        ("os_beats_sibling", linux, {"linux": "linux", "linux_arm64": "arm64"}, "linux"),
    ]
    if _builds_android():
        cases.append(("android_name", str(Label("//platforms:android_x86_64")), {"android_arm64": "arm64", "android_x86_64": "x86_64", "default": "default"}, "x86_64"))
    for case, platform, branches, _value in cases:
        platform_subject(name = "{}_{}".format(name, case), platform = platform, value = platform_select(branches))
    _value_test(name, size, {case: value for case, _platform, _branches, value in cases})

def libc_analysis_tests(name, size):
    """Checks each libc platform and its base platform match the rules_rs config_setting of their own Rust triple."""
    cases = []
    for base in sorted(TABLE):
        row = TABLE[base]
        for libc, variant in sorted(row["libc"].items()):
            cases.append((base, row["rust"]))
            cases.append((base + "_" + libc, variant["rust"]))
    branches = {"@rules_rs//rs/platforms/config:" + triple: triple for _, triple in cases}
    for platform, _triple in cases:
        platform_subject(name = "{}_{}".format(name, platform), platform = str(Label("//tools/platforms:" + platform)), value = select(branches))
    _value_test(name, size, dict(cases))
