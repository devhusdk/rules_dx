"""Analysis tests for the Rust link flags and linker the Windows cross targets resolve to."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core:msvc_crt.bzl", "MSVC_STATIC_CRT_CONFIG")
load("//core:platform.bzl", "msvc_crt_static_flag")
load("//core:platform_analysistest.bzl", "platform_actions_test", "platform_analysistest", "platform_target_test")
load("//rust/private:defs.bzl", "CLANG_CL_LINK_FLAGS", "rust_libstdcxx_upstream")

visibility("private")

_COMPILER = str(Label("//cc:compiler"))
_EXTRA_RUSTC_FLAG = str(Label("@rules_rust//rust/settings:extra_rustc_flag"))
_LINKER_PREFERENCE = str(Label("@rules_rust//rust/settings:toolchain_linker_preference"))
_RUST_TOOLCHAIN_TYPE = "@rules_rust//rust:toolchain_type"
_MSVCSTL_PLATFORM = "windows_x86_64_msvcstl"

_FlagsInfo = provider(doc = "The rustc flags the Rust upstream link selects resolved to.", fields = ["flags"])

def _probe_impl(ctx):
    return [_FlagsInfo(flags = ctx.attr.rustc_flags)]

_flags_probe = rule(
    implementation = _probe_impl,
    attrs = {"rustc_flags": attr.string_list()},
)

def _libcxx_impl(ctx):
    env = analysistest.begin(ctx)
    flags = analysistest.target_under_test(env)[_FlagsInfo].flags
    for flag in CLANG_CL_LINK_FLAGS:
        asserts.equals(env, ctx.attr.libcxx, flag in flags, "%s in %s" % (flag, flags))
    return analysistest.end(env)

def _make(platform):
    return platform_analysistest(
        _libcxx_impl,
        attrs = {"libcxx": attr.bool(mandatory = True)},
        config_settings = {
            "//command_line_option:platforms": platform,
            _COMPILER: "llvm",
        },
    )

_windows_arm64_test = _make(str(Label("//tools/platforms:windows_arm64")))
_windows_x86_64_test = _make(str(Label("//tools/platforms:windows_x86_64")))
_windows_x86_64_msvcstl_test = _make(str(Label("//rust/tests:" + _MSVCSTL_PLATFORM)))

def _gnullvm_impl(env, target):
    asserts.equals(env, env.ctx.attr.triple, target[_LinkerInfo].triple)

def _make_gnullvm(platform):
    return platform_target_test(
        _gnullvm_impl,
        attrs = {"triple": attr.string(mandatory = True)},
        config_settings = {"//command_line_option:platforms": str(Label("//tools/platforms:" + platform))},
    )

_windows_arm64_no_msvc_test = _make_gnullvm("windows_arm64_no_msvc")
_windows_x86_64_no_msvc_test = _make_gnullvm("windows_x86_64_no_msvc")

_LinkerInfo = provider(doc = "The linker of the resolved Rust toolchain, its preference and its type.", fields = ["linker", "preference", "triple", "type"])

def _linker_probe_impl(ctx):
    toolchain = ctx.toolchains[_RUST_TOOLCHAIN_TYPE]
    return [_LinkerInfo(linker = toolchain.linker.basename, preference = toolchain.linker_preference, triple = toolchain.target_triple.str, type = toolchain.linker_type)]

_linker_probe = rule(
    implementation = _linker_probe_impl,
    toolchains = [_RUST_TOOLCHAIN_TYPE],
)

def _linker_impl(env, target):
    info = target[_LinkerInfo]
    asserts.equals(env, "direct", info.type)
    asserts.equals(env, "rust", info.preference)
    asserts.true(env, info.linker in ["msvc_link", "msvc_link.exe"], "the linker is not msvc_link: " + info.linker)

def _make_linker(platform):
    return platform_target_test(
        _linker_impl,
        config_settings = {
            "//command_line_option:platforms": str(Label("//tools/platforms:" + platform)),
            _LINKER_PREFERENCE: "none",
        },
    )

_windows_arm64_linker_test = _make_linker("windows_arm64")
_windows_x86_64_linker_test = _make_linker("windows_x86_64")

def cross_link_tests(name, size = "small"):
    """Checks the clang-cl libc++ link flags per C++ stdlib and the rust-lld linker on Windows cross platforms."""
    probe = name + "_probe"
    _flags_probe(
        name = probe,
        rustc_flags = rust_libstdcxx_upstream({}, link = True)["rustc_flags"],
    )
    native.platform(
        name = _MSVCSTL_PLATFORM,
        constraint_values = ["@llvm//constraints/cxxstdlib:msvcstl"],
        parents = [Label("//tools/platforms:windows_x86_64")],
    )
    _windows_arm64_test(name = name + "_windows_arm64", target_under_test = ":" + probe, libcxx = True, size = size)
    _windows_x86_64_test(name = name + "_windows_x86_64", target_under_test = ":" + probe, libcxx = True, size = size)
    _windows_x86_64_msvcstl_test(name = name + "_windows_x86_64_msvcstl", target_under_test = ":" + probe, libcxx = False, size = size)
    linker_probe = name + "_linker_probe"
    _linker_probe(name = linker_probe)
    _windows_arm64_linker_test(name = name + "_windows_arm64_linker", target_under_test = ":" + linker_probe, size = size)
    _windows_x86_64_linker_test(name = name + "_windows_x86_64_linker", target_under_test = ":" + linker_probe, size = size)
    _windows_arm64_no_msvc_test(name = name + "_windows_arm64_no_msvc", target_under_test = ":" + linker_probe, triple = "aarch64-pc-windows-gnullvm", size = size)
    _windows_x86_64_no_msvc_test(name = name + "_windows_x86_64_no_msvc", target_under_test = ":" + linker_probe, triple = "x86_64-pc-windows-gnullvm", size = size)
    native.test_suite(
        name = name,
        tests = [
            ":" + name + "_windows_arm64_no_msvc",
            ":" + name + "_windows_x86_64_no_msvc",
            ":" + name + "_windows_arm64",
            ":" + name + "_windows_arm64_linker",
            ":" + name + "_windows_x86_64",
            ":" + name + "_windows_x86_64_linker",
            ":" + name + "_windows_x86_64_msvcstl",
        ],
    )

_STATIC_CRT = ["libcmt.lib", "libcmtd.lib"]
_DYNAMIC_CRT = ["msvcrt.lib", "msvcrtd.lib"]

def _crt_check(static):
    def check(env, actions):
        links = [action.argv for action in actions if action.mnemonic == "Rustc"]
        asserts.equals(env, 1, len(links), "Rustc actions")
        argv = links[0] if links else []
        asserts.equals(env, static, "-Ctarget-feature=+crt-static" in argv, "+crt-static in the Rustc argv")
        crts = [arg.rpartition("DEFAULTLIB:")[2].lower() for arg in argv if "DEFAULTLIB:" in arg.upper()]
        want, other = (_STATIC_CRT, _DYNAMIC_CRT) if static else (_DYNAMIC_CRT, _STATIC_CRT)
        asserts.true(env, [crt for crt in crts if crt in want], "no %s default lib in %s" % (want, crts))
        asserts.equals(env, [], [crt for crt in crts if crt in other], "default libs of the other CRT")
        search = "/static" if static else "/dynamic"
        stray = "/dynamic" if static else "/static"
        paths = [arg.rpartition("LIBPATH:")[2] for arg in argv if "LIBPATH:" in arg.upper()]
        asserts.equals(env, [], [path for path in paths if path.endswith(stray)], "CRT search paths besides " + search)

    return check

def _make_crt(platform, static, below = {}):
    settings = below | {
        "//command_line_option:platforms": str(Label("//tools/platforms:" + platform)),
        _EXTRA_RUSTC_FLAG: ["-Ctarget-feature=+crt-static"] if static else [],
    }
    return platform_actions_test(_crt_check(static), config_settings = settings)

_windows_arm64_static_crt_test = _make_crt("windows_arm64", True)
_windows_arm64_dynamic_crt_test = _make_crt("windows_arm64", False)
_windows_x86_64_static_crt_test = _make_crt("windows_x86_64", True)
_windows_x86_64_dynamic_crt_test = _make_crt("windows_x86_64", False)

def _linux_check(env, actions):
    argv = [arg for action in actions if action.mnemonic == "Rustc" for arg in action.argv]
    asserts.true(env, argv, "no Rustc action")
    asserts.equals(env, [], [arg for arg in argv if msvc_crt_static_flag(arg)], "MSVC CRT flags in the Rustc argv")

_linux_x86_64_windows_flags_test = platform_actions_test(_linux_check, config_settings = {
    "//command_line_option:platforms": str(Label("//tools/platforms:linux_x86_64")),
    _EXTRA_RUSTC_FLAG: ["-Ctarget-feature=+crt-static"],
})
_dynamic_crt_below_static_test = _make_crt("windows_x86_64", False, MSVC_STATIC_CRT_CONFIG)

def crt_link_tests(name, targets, size = "small"):
    """Checks that Rust upstreams built without their forwarder link the CRT +crt-static picks, also below a Rust target with the static CRT."""
    tests = []
    for target in targets:
        for suffix, test in [
            ("windows_arm64_static", _windows_arm64_static_crt_test),
            ("windows_arm64_dynamic", _windows_arm64_dynamic_crt_test),
            ("windows_x86_64_static", _windows_x86_64_static_crt_test),
            ("windows_x86_64_dynamic", _windows_x86_64_dynamic_crt_test),
            ("windows_x86_64_dynamic_below_static", _dynamic_crt_below_static_test),
            ("linux_x86_64_windows_flags", _linux_x86_64_windows_flags_test),
        ]:
            test_name = "%s_%s_%s" % (name, Label(target).name, suffix)
            test(name = test_name, target_under_test = target, size = size)
            tests.append(":" + test_name)
    native.test_suite(name = name, tests = tests)

def _pdb_check(stripped):
    def check(env, actions):
        links = [action for action in actions if action.mnemonic == "Rustc"]
        asserts.true(env, links, "no Rustc action")
        for link in links:
            pdbs = [output.basename for output in link.outputs.to_list() if output.extension == "pdb"]
            asserts.equals(env, stripped, "--codegen=link-arg=/DEBUG:NONE" in link.argv, "/DEBUG:NONE in the Rustc argv")
            asserts.equals(env, not stripped, bool(pdbs), "a declared PDB, got %s" % pdbs)

    return check

def _make_pdb(platform, compilation_mode, stripped = False):
    settings = {
        "//command_line_option:compilation_mode": compilation_mode,
        "//command_line_option:platforms": str(Label("//tools/platforms:" + platform)),
    }
    return platform_actions_test(_pdb_check(stripped), config_settings = settings)

_windows_arm64_opt_pdb_test = _make_pdb("windows_arm64", "opt", stripped = True)
_windows_arm64_opt_debuginfo_pdb_test = _make_pdb("windows_arm64", "opt")
_windows_arm64_fastbuild_pdb_test = _make_pdb("windows_arm64", "fastbuild")
_windows_x86_64_opt_pdb_test = _make_pdb("windows_x86_64", "opt", stripped = True)
_windows_x86_64_opt_debuginfo_pdb_test = _make_pdb("windows_x86_64", "opt")
_windows_x86_64_fastbuild_pdb_test = _make_pdb("windows_x86_64", "fastbuild")

def pdb_link_tests(name, target, debuginfo_target, size = "small"):
    """Checks that an MSVC Rust link passes /DEBUG:NONE and declares no PDB exactly when the compilation mode strips debug info and the crate sets no debuginfo level."""
    tests = []
    for suffix, test, under_test in [
        ("windows_arm64_opt", _windows_arm64_opt_pdb_test, target),
        ("windows_arm64_opt_debuginfo", _windows_arm64_opt_debuginfo_pdb_test, debuginfo_target),
        ("windows_arm64_fastbuild", _windows_arm64_fastbuild_pdb_test, target),
        ("windows_x86_64_opt", _windows_x86_64_opt_pdb_test, target),
        ("windows_x86_64_opt_debuginfo", _windows_x86_64_opt_debuginfo_pdb_test, debuginfo_target),
        ("windows_x86_64_fastbuild", _windows_x86_64_fastbuild_pdb_test, target),
    ]:
        test(name = "%s_%s" % (name, suffix), target_under_test = under_test, size = size)
        tests.append(":%s_%s" % (name, suffix))
    native.test_suite(name = name, tests = tests)
