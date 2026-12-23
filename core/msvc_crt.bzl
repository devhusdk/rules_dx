"""Analysis-time check that Rust and its C/C++ deps agree on the MSVC CRT."""

load("//core:platform.bzl", "moved_platform_transition", "msvc_crt_static_flag")
load("//core:platform_key.bzl", "target_is_windows", "windows_os_attr")
load("//core:wrapper.bzl", "dx_upstream")

visibility("public")

DxMsvcCrtInfo = provider(
    doc = "How a target and its deps pick the MSVC CRT.",
    fields = {
        "crt_static": "Whether a Rust compile action sets +crt-static.",
        "dynamic": "Depset of labels compiled with /MD or /MDd.",
    },
)

_DYNAMIC = ["/MD", "/MDd"]

_NOT_WINDOWS = DxMsvcCrtInfo(crt_static = False, dynamic = depset())

MSVC_CRT_FROM_RUST = "//core:msvc_crt_from_rust"
MSVC_STATIC_CRT = ["-dynamic_link_msvcrt", "static_link_msvcrt"]
_FEATURES = "//command_line_option:features"
MSVC_STATIC_CRT_CONFIG = {_FEATURES: MSVC_STATIC_CRT, str(Label(MSVC_CRT_FROM_RUST)): True}
_COPT = "//command_line_option:copt"

MSVC_LEGACY_WIDE_STDIO = "/U_CRT_STDIO_ISO_WIDE_SPECIFIERS"

def msvc_coverage_copts(copts, msvc, coverage):
    """Returns copts that undefine ISO wide stdio when MSVC C links rustc's legacy-stdio profiler runtime."""
    if msvc and coverage and MSVC_LEGACY_WIDE_STDIO not in copts:
        return copts + [MSVC_LEGACY_WIDE_STDIO]
    return copts

def with_msvc_static_crt(features):
    """Returns features with the static MSVC CRT added."""
    return features + [f for f in MSVC_STATIC_CRT if f not in features]

def msvc_crt_static_settings(features):
    """Returns the features and flag after a Rust target forces the static CRT on its subtree."""
    return {
        _FEATURES: with_msvc_static_crt(features),
        MSVC_CRT_FROM_RUST: True,
    }

def msvc_crt_reset_settings(features, from_rust):
    """Returns the features and flag for a cc_binary: drop the static CRT only when Rust forced it."""
    if not from_rust:
        return {_FEATURES: features, MSVC_CRT_FROM_RUST: from_rust}
    return {
        _FEATURES: [f for f in features if f not in MSVC_STATIC_CRT],
        MSVC_CRT_FROM_RUST: False,
    }

def _crt_reset_impl(settings, _attr, _platforms):
    out = msvc_crt_reset_settings(settings[_FEATURES], settings[MSVC_CRT_FROM_RUST])
    out[_COPT] = [c for c in settings[_COPT] if c != MSVC_LEGACY_WIDE_STDIO]
    return out

dx_msvc_crt_reset_transition = moved_platform_transition(
    _crt_reset_impl,
    inputs = [_FEATURES, MSVC_CRT_FROM_RUST, _COPT],
    outputs = [_FEATURES, MSVC_CRT_FROM_RUST, _COPT],
)

def _crt_static(argv):
    return any([msvc_crt_static_flag(arg) for arg in argv])

def _swift_static_crt(argv):
    for i in range(len(argv) - 1):
        if argv[i] == "-libc" and argv[i + 1] in ["MT", "MTd"]:
            return True
    return False

def _dynamic_compile(action):
    if action.mnemonic == "CppCompile":
        argv = action.argv or []
        return any([flag in argv for flag in _DYNAMIC])
    return action.mnemonic == "SwiftCompile" and not _swift_static_crt(action.argv or [])

def _dx_msvc_crt_aspect_impl(target, ctx):
    if not target_is_windows(ctx):
        return [_NOT_WINDOWS]
    crt_static = False
    dynamic = []
    transitive = []
    recorded = False
    for name in ["deps", "link_deps", "crate", "upstream"]:
        value = getattr(ctx.rule.attr, name, None)
        if value == None:
            continue
        for dep in value if type(value) == "list" else [value]:
            if DxMsvcCrtInfo in dep:
                crt_static = crt_static or dep[DxMsvcCrtInfo].crt_static
                transitive.append(dep[DxMsvcCrtInfo].dynamic)
    for action in target.actions:
        if crt_static and recorded:
            break
        if action.mnemonic == "Rustc":
            crt_static = crt_static or _crt_static(action.argv or [])
        elif not recorded and _dynamic_compile(action):
            dynamic.append(str(target.label))
            recorded = True
    return [DxMsvcCrtInfo(
        crt_static = crt_static,
        dynamic = depset(dynamic, transitive = transitive),
    )]

dx_msvc_crt_aspect = aspect(
    implementation = _dx_msvc_crt_aspect_impl,
    attr_aspects = ["deps", "link_deps", "crate", "upstream"],
    attrs = {"_windows_os": windows_os_attr()},
    doc = "Records +crt-static Rust compiles, /MD C/C++ compiles and Swift compiles without -libc MT on Windows.",
)

def dx_msvc_crt_validate(ctx):
    """Fails when a +crt-static Rust target links a C/C++ dep compiled /MD."""
    upstream = dx_upstream(ctx)
    if DxMsvcCrtInfo not in upstream:
        return
    info = upstream[DxMsvcCrtInfo]
    if not info.crt_static:
        return
    dynamic = info.dynamic.to_list()
    if dynamic:
        fail("MSVC CRT mismatch: {} links Rust with +crt-static (/MT) but {} is compiled /MD".format(ctx.label, ", ".join(dynamic)))
