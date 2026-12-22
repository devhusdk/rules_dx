"""Unit and analysis tests for platform names, platform_select and platform_transition."""

load("@dx_platforms//:host.bzl", "HOST")
load("//core:failure_test.bzl", "failure_test_rule")
load("//core:platform_support.bzl", "lang_cells")
load("//core/modules:platforms.bzl", TABLE = "PLATFORMS")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//platforms:defs.bzl", "PLATFORM_NAMES", "platform_select")
load("//platforms/private:names.bzl", "full_name", "host_name", "matches", "platforms_error")
load("//platforms/private:select.bzl", "os_label", "resolve")
load("//platforms/private:target.bzl", "current_error", "min_os_error", "move_to", "transition_error")
load(":subject.bzl", "moved_subject", "platform_subject")

_unknown_current_test = failure_test_rule(config_settings = {str(Label("//platforms:current")): "android"})

def names_unit_tests(name, size):
    """Checks host names, entry matching and platforms list errors."""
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
            expect_equal("full name matches itself", matches("ios_arm64", "ios_arm64"), True),
            expect_equal("os name matches its cpus", matches("android", "android_x86_64"), True),
            expect_equal("os name skips other os", matches("linux", "macos_arm64"), False),
            expect_equal("full name skips its sibling", matches("ios_arm64", "ios_sim_arm64"), False),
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
            expect_equal("valid native list", platforms_error(["ios_arm64", "ios_sim_arm64"], True), ""),
            expect_equal("os name on a jvm rule", platforms_error(["android"], False), ""),
            expect_equal(
                "os name on a native rule",
                platforms_error(["android"], True),
                "android needs a cpu: android_arm32 or android_arm64 or android_x86_64",
            ),
            expect_equal("duplicate entry", platforms_error(["linux_arm64", "linux_arm64"], False), "platforms lists linux_arm64 twice"),
            expect_equal(
                "unknown entry",
                platforms_error(["linux_amd64"], False).startswith("unknown platform linux_amd64: use one of android, android_arm32, android_arm64,"),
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
            expect_equal("full names that cover an os drop its arm", [web_names.names, web_names.oses], [{"web_wasm32": "full"}, {}]),
            expect_equal("posix group", sorted(resolve({"posix": 1}).oses.keys()), ["android", "ios", "linux", "macos"]),
            expect_equal("os arm label", str(os_label("linux")).endswith("//platforms:os_linux"), True),
        ],
    )

def transition_unit_tests(name, size):
    """Checks when platform_transition moves a target and which min_os keys it takes."""
    starlark_test(
        name = name,
        size = size,
        mode = "unit",
        checks = [
            expect_equal("no platforms stays", move_to([], "ios_arm64"), ""),
            expect_equal("listed current stays", move_to(["ios_arm64", "ios_sim_arm64"], "ios_sim_arm64"), ""),
            expect_equal("os entry covers current", move_to(["android"], "android_x86_64"), ""),
            expect_equal("os-only entry moves to its first name", move_to(["android"], "linux_x86_64"), "android_arm64"),
            expect_equal("os-only entry moves from an unknown host", move_to(["android"], ""), "android_arm64"),
            expect_equal("os-only entry takes its listed name", move_to(["android", "android_x86_64"], "linux_x86_64"), "android_x86_64"),
            expect_equal("os-only web entry", move_to(["web", "linux"], "windows_x86_64"), "web_wasm32"),
            expect_equal("empty current is valid", current_error(""), ""),
            expect_equal("full current is valid", current_error("ios_sim_arm64"), ""),
            expect_equal(
                "os-only current",
                current_error("android"),
                "--@rules_dx//platforms:current=android is not a platform name: use one of " + ", ".join(PLATFORM_NAMES),
            ),
            expect_equal("unknown current name does not match", matches("linux", "freebsd_x86_64"), False),
            expect_equal("os-only linux entry moves to x86_64 from macos", move_to(["linux"], "macos_arm64"), "linux_x86_64"),
            expect_equal("os-only windows entry moves to x86_64 from linux", move_to(["windows"], "linux_x86_64"), "windows_x86_64"),
            expect_equal(
                "unknown entry fails the transition with the list error",
                transition_error("", ["linux_amd64"], {}).startswith("unknown platform linux_amd64: use one of android, android_arm32, android_arm64,"),
                True,
            ),
            expect_equal("duplicate entry fails the transition", transition_error("", ["web", "web"], {}), "platforms lists web twice"),
            expect_equal("valid transition inputs", transition_error("", ["android", "linux_arm64"], {"android": "29"}), ""),
            expect_equal("unlisted current moves to the first", move_to(["ios_arm64", "ios_sim_arm64"], "macos_arm64"), "ios_arm64"),
            expect_equal("valid min_os", min_os_error({"android": "29", "ios": "17.0"}), ""),
            expect_equal("unknown min_os", min_os_error({"tvos": "1"}), "min_os: unknown OS tvos: use one of android, ios, macos, windows"),
        ],
    )

_SELECT = {
    "wasm": "wasm",
    "web": "web",
    "web_wasm32": "web_wasm32",
    "default": "host",
}

_TRANSITION_SUBJECTS = ["android", "min_os", "os_key", "os_only", "stay", "wasi", "web", "web_os"]

def transition_subjects(host):
    """Returns the subjects a host analyzes; android needs an NDK cc toolchain that runs on the host."""
    return [subject for subject in _TRANSITION_SUBJECTS if subject != "android" or host in lang_cells("android")]

def transition_analysis_tests(name, size):
    """Moves subjects with platform_transition and reads the flags and a platform_select value."""
    moved_subject(name = name + "_stay", value = platform_select(_SELECT))
    moved_subject(name = name + "_os_only", platforms = ["linux", "macos", "windows"], value = platform_select(_SELECT))
    moved_subject(name = name + "_wasi", platforms = ["wasip1_wasm32"], value = platform_select(_SELECT))
    moved_subject(name = name + "_web", platforms = ["web_wasm32"], value = platform_select(_SELECT))
    moved_subject(name = name + "_min_os", min_os = {"android": "29"}, value = platform_select(_SELECT))
    subjects = transition_subjects(HOST)
    if "android" in subjects:
        moved_subject(name = name + "_android", platforms = ["android"], value = platform_select(_SELECT))
    moved_subject(name = name + "_web_os", platforms = ["web"], value = platform_select(_SELECT))

    moved_subject(name = name + "_os_key", value = platform_select({"linux": "os", "macos": "os", "windows": "os"}))
    observations = []
    for subject, fields in [
        ("android", {"current": "android_arm64", "min_os_android": "", "value": "host"}),
        ("min_os", {"current": "", "min_os_android": "29", "value": "host"}),
        ("os_key", {"current": "", "min_os_android": "", "value": "os"}),
        ("os_only", {"current": "", "min_os_android": "", "value": "host"}),
        ("stay", {"current": "", "min_os_android": "", "value": "host"}),
        ("wasi", {"current": "wasip1_wasm32", "min_os_android": "", "value": "wasm"}),
        ("web", {"current": "web_wasm32", "min_os_android": "", "value": "web_wasm32"}),
        ("web_os", {"current": "web_wasm32", "min_os_android": "", "value": "web_wasm32"}),
    ]:
        if subject not in subjects:
            continue
        label = "//platforms/tests:{}_{}".format(name, subject)
        observations.append("subject " + label)
        for key in ["current", "min_os_android", "value"]:
            observations.append("field {}={}".format(key, fields[key]))
        observations += [
            "aspect_field aspect_seen=True",
            "aspect_field field_count=3",
            "aspect_field has_subject=True",
            "aspect_field subject_label=" + label,
            "aspect_field transitive_count=0",
        ]
    starlark_test(
        name = name,
        size = size,
        mode = "analysis",
        subjects = [":{}_{}".format(name, subject) for subject in subjects],
        expected_observations = "\n".join(observations),
    )

def unknown_current_tests(name, size):
    """Checks that the current flag names the valid platforms when it holds an unknown name."""
    _unknown_current_test(
        name = name,
        size = size,
        target_under_test = "//platforms:current",
        expected_failure_substring = "invalid value 'android'. Allowed values are [\"\", \"android_arm32\", \"android_arm64\", \"android_x86_64\",",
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
        ("android_name", str(Label("//platforms:android_x86_64")), {"android_arm64": "arm64", "android_x86_64": "x86_64", "default": "default"}, "x86_64"),
        ("ios_device", str(Label("//platforms:ios_arm64")), {"default": "default", "ios_arm64": "device", "ios_sim_arm64": "simulator"}, "device"),
        ("ios_simulator", str(Label("//platforms:ios_sim_arm64")), {"default": "default", "ios_arm64": "device", "ios_sim_arm64": "simulator"}, "simulator"),
        ("os_beats_sibling", linux, {"linux": "linux", "linux_arm64": "arm64"}, "linux"),
    ]
    observations = []
    for case, platform, branches, value in sorted(cases):
        platform_subject(name = "{}_{}".format(name, case), platform = platform, value = platform_select(branches))
        label = "//platforms/tests:{}_{}".format(name, case)
        observations += [
            "subject " + label,
            "field value=" + value,
            "aspect_field aspect_seen=True",
            "aspect_field field_count=1",
            "aspect_field has_subject=True",
            "aspect_field subject_label=" + label,
            "aspect_field transitive_count=0",
        ]
    starlark_test(
        name = name,
        size = size,
        mode = "analysis",
        subjects = [":{}_{}".format(name, case[0]) for case in cases],
        expected_observations = "\n".join(observations),
    )

def libc_analysis_tests(name, size):
    """Checks each libc platform and its base platform match the rules_rs config_setting of their own Rust triple."""
    cases = []
    for base in sorted(TABLE):
        row = TABLE[base]
        for libc, variant in sorted(row["libc"].items()):
            cases.append((base, row["rust"]))
            cases.append((base + "_" + libc, variant["rust"]))
    branches = {"@rules_rs//rs/platforms/config:" + triple: triple for _, triple in cases}
    observations = []
    for platform, triple in cases:
        subject = "{}_{}".format(name, platform)
        platform_subject(name = subject, platform = str(Label("//tools/platforms:" + platform)), value = select(branches))
        label = "//platforms/tests:" + subject
        observations += [
            "subject " + label,
            "field value=" + triple,
            "aspect_field aspect_seen=True",
            "aspect_field field_count=1",
            "aspect_field has_subject=True",
            "aspect_field subject_label=" + label,
            "aspect_field transitive_count=0",
        ]
    starlark_test(
        name = name,
        size = size,
        mode = "analysis",
        subjects = [":{}_{}".format(name, platform) for platform, _ in cases],
        expected_observations = "\n".join(observations),
    )
