"""Tests for the dx_cc_toolchains hub."""

load("//cc/private/toolchain:apple_platforms.bzl", "APPLE_PLATFORMS", "apple_constraints")
load("//cc/private/toolchain:hub.bzl", "CC_TOOLCHAIN_TYPE", "cc_hub", "cc_hub_bootstrap", "cc_hub_bootstrap_entries", "cc_hub_entries", "cc_hub_files", "cc_hub_names")
load("//core:toolchain.bzl", "hub_checks")
load("//core/testing:defs.bzl", "expect_equal", "expect_true", "starlark_test")

visibility("private")

_FIRST = [
    "gcc_musl_unsupported",
    "gcc_linux_x86_64",
    "gcc_linux_x86_64_to_arm64",
    "gcc_linux_arm64",
    "gcc_linux_arm64_to_x86_64",
    "gcc_unsupported",
    "msvc_windows_x86_64",
    "msvc_windows_x86_64_to_arm64",
    "msvc_windows_arm64",
    "msvc_windows_arm64_to_x86_64",
    "msvc_unsupported",
    "llvm_fuzzer_macos_arm64",
    "llvm_fuzzer_macos_x86_64",
]

_STAGE0 = str(Label("@llvm//toolchain:bootstrap_stage0_prebuilt_seed"))

_LATER_STAGES = [str(Label("@llvm//toolchain:bootstrap_" + stage)) for stage in ["stage1_from_source", "stage2_lto_and_fdo_instrumented", "stage3_lto_and_fdo_applied"]]

_MSVC_ABI = str(Label("@llvm//constraints/windows/abi:msvc"))

_MSVC_ABI_SETTINGS = [str(Label("@llvm//platforms/config:windows_%s_msvc" % cpu)) for cpu in ["aarch64", "x86_64"]]

_OS_CONSTRAINTS = {"linux": ["linux"], "macos": ["macos", "osx"], "windows": ["windows"]}

_CPU_CONSTRAINTS = {"aarch64": ["aarch64", "arm64"], "x86_64": ["x86_64"]}

_DEFAULT_SETTINGS = [str(Label("//config:toolchains_on")), str(Label("//config:toolchains_gate")), _STAGE0]

def _platform(os, cpu):
    return ["@platforms//os:" + name for name in _OS_CONSTRAINTS[os]] + ["@platforms//cpu:" + name for name in _CPU_CONSTRAINTS[cpu]]

def _contains(values, wanted):
    return all([value in values for value in wanted or []])

def _resolve(entries, execution, target, settings):
    for e in entries:
        if e.toolchain_type == CC_TOOLCHAIN_TYPE and _contains(execution, e.exec_compatible_with) and _contains(target, e.target_compatible_with) and _contains(settings, e.target_settings):
            return e.toolchain
    return None

def _resolution_cases():
    cases = [
        struct(
            name = "%s from macos_%s" % (arch, cpu),
            execution = _platform("macos", cpu),
            target = apple_constraints(arch),
            settings = _DEFAULT_SETTINGS,
            toolchain = Label("@apple_support//toolchain"),
        )
        for arch in APPLE_PLATFORMS
        for cpu in _CPU_CONSTRAINTS
    ]
    for os in _OS_CONSTRAINTS:
        for cpu in _CPU_CONSTRAINTS:
            for target_cpu in _CPU_CONSTRAINTS:
                target = _platform("windows", target_cpu)
                cases.extend([
                    struct(
                        name = "windows_%s msvc from %s_%s" % (target_cpu, os, cpu),
                        execution = _platform(os, cpu),
                        target = target + [_MSVC_ABI],
                        settings = _DEFAULT_SETTINGS,
                        toolchain = Label("//cc/private/toolchain/clang_cl:%s_%s_cc_toolchain" % (os, cpu)),
                    ),
                    struct(
                        name = "windows_%s mingw from %s_%s" % (target_cpu, os, cpu),
                        execution = _platform(os, cpu),
                        target = target,
                        settings = _DEFAULT_SETTINGS + [str(Label("@llvm//platforms/config:windows_%s_mingw_compatible" % target_cpu))],
                        toolchain = Label("@llvm//toolchain:%s_%s_cc_toolchain" % (os, cpu)),
                    ),
                ])
    return cases

def _accepts_all_of(first, second):
    return first.toolchain_type == second.toolchain_type and _contains(second.exec_compatible_with or [], first.exec_compatible_with) and _contains(second.target_compatible_with or [], first.target_compatible_with) and _contains(second.target_settings, first.target_settings)

def _unreachable(entries):
    return [e.name for i, e in enumerate(entries) if any([_accepts_all_of(earlier, e) for earlier in entries[:i]])]

def _split_by_execution_platform(entries):
    names = {}
    for e in entries:
        if e.toolchain_type == CC_TOOLCHAIN_TYPE:
            names.setdefault((e.toolchain, tuple(e.target_compatible_with or []), tuple(e.target_settings)), []).append(e.name)
    return [group for group in names.values() if len(group) > 1]

def _msvc_abi_constrained(entries):
    return [e.name for e in entries if _MSVC_ABI in (e.target_compatible_with or [])]

def _msvc_abi_targets(entries):
    return [e.name for e in entries if e.name.startswith("clang_cl_") or (e.name.startswith("llvm_") and e.name.endswith("_msvc"))]

def _msvc_abi_settings(entries):
    return [e.name for e in entries if [s for s in e.target_settings if s in _MSVC_ABI_SETTINGS]]

def _stages(entries):
    return sorted({s: True for e in entries for s in e.target_settings if s == _STAGE0 or s in _LATER_STAGES}.keys())

def _first(names, prefix):
    return [i for i, name in enumerate(names) if name.startswith(prefix)][0]

def cc_hub_tests(name, size):
    """Asserts the hub registers the stage0 C and C++ toolchains in order and keeps later LLVM stages unregistered."""
    entries = cc_hub_entries()
    bootstrap = cc_hub_bootstrap_entries()
    names = [e.name for e in entries]
    hub_names = cc_hub_names()
    rest = names[len(_FIRST):]
    cases = _resolution_cases()
    starlark_test(
        name = name,
        size = size,
        mode = "load",
        checks = hub_checks(cc_hub(), CC_TOOLCHAIN_TYPE, len(entries)) + [
            expect_equal("sorted names are the registration order", sorted(hub_names), hub_names),
            expect_equal("names are unique", len({n: True for n in hub_names}), len(hub_names)),
            expect_equal("hub names end with the toolchain name", [n.partition("_")[2] for n in hub_names], names),
            expect_equal("gcc, msvc and the fuzzer come first, the musl guard before gcc and each other guard last", names[:len(_FIRST)], _FIRST),
            expect_true("xcode before clang-cl before llvm", _first(rest, "xcode_") < _first(rest, "clang_cl_") and _first(rest, "clang_cl_") < _first(rest, "llvm_")),
            expect_equal("registered llvm toolchains select stage0 only", _stages(entries), [_STAGE0]),
            expect_true("some registered toolchains target the msvc abi", len(_msvc_abi_targets(entries)) > 0),
            expect_equal("each platform pair resolves to its toolchain", {c.name: _resolve(entries, c.execution, c.target, c.settings) for c in cases}, {c.name: str(c.toolchain) for c in cases}),
            expect_equal("every toolchain can be selected", _unreachable(entries), []),
            expect_equal("a toolchain is declared once for all its execution platforms", _split_by_execution_platform(entries), []),
            expect_equal("msvc abi toolchains constrain the target abi", _msvc_abi_constrained(entries), _msvc_abi_targets(entries)),
            expect_equal("no toolchain needs a config_setting for the msvc abi", _msvc_abi_settings(entries), []),
        ],
    )
    starlark_test(
        name = name + "_bootstrap",
        size = size,
        mode = "load",
        checks = hub_checks(cc_hub_bootstrap(), CC_TOOLCHAIN_TYPE, len(bootstrap)) + [
            expect_equal("the bootstrap package holds stage1 to stage3", _stages(bootstrap), sorted(_LATER_STAGES)),
            expect_equal("bootstrap names are unique", len({e.name: True for e in bootstrap}), len(bootstrap)),
            expect_equal("bootstrap msvc toolchains constrain the target abi", _msvc_abi_constrained(bootstrap), _msvc_abi_targets(bootstrap)),
            expect_equal("no bootstrap toolchain needs a config_setting for the msvc abi", _msvc_abi_settings(bootstrap), []),
            expect_equal("every bootstrap toolchain is gated on toolchains_on", [e.name for e in bootstrap if str(Label("//config:toolchains_on")) not in e.target_settings], []),
        ],
    )
    starlark_test(
        name = name + "_off",
        size = size,
        mode = "load",
        checks = [
            expect_equal("off writes both packages without a toolchain", cc_hub_files("off"), {"BUILD.bazel": "", "bootstrap/BUILD.bazel": ""}),
            expect_equal("unset writes every toolchain", cc_hub_files(None), {"BUILD.bazel": cc_hub(), "bootstrap/BUILD.bazel": cc_hub_bootstrap()}),
        ],
    )
