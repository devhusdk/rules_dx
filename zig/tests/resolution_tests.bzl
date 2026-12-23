"""Analysis tests that the Zig target toolchain resolved for a platform and ABI does not change."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS", "PLATFORMS")
load("//tools/testing/conformance:resolution.bzl", "resolution_forward_args", "resolution_suite")

visibility("private")

_TARGET_TYPE = str(Label("//zig:target_toolchain_type"))

ResolvedInfo = provider(doc = "The Zig target a platform resolves to.", fields = {"target": "The zig -target string."})

def _resolved_impl(ctx):
    return [ResolvedInfo(target = ctx.toolchains[_TARGET_TYPE].zigtargetinfo.target)]

_resolved = rule(
    implementation = _resolved_impl,
    doc = "Reports the Zig target of the target toolchain resolved for its platform.",
    toolchains = [_TARGET_TYPE],
)

_forward = rule(
    doc = "Forwards the resolved toolchains built for an exec and target platform.",
    **resolution_forward_args(ResolvedInfo),
)

def _test_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, ctx.attr.want, analysistest.target_under_test(env)[ResolvedInfo].target)
    return analysistest.end(env)

_test = analysistest.make(_test_impl, attrs = {"want": attr.string(mandatory = True)})

_CASES = [
    ("linux_x86_64", "", "x86_64-linux-gnu.2.17"),
    ("linux_x86_64", "gnu", "x86_64-linux-gnu.2.17"),
    ("linux_x86_64", "musl", "x86_64-linux-musl"),
    ("linux_x86_64", "none", "x86_64-linux-none"),
    ("linux_arm64", "", "aarch64-linux-gnu.2.17"),
    ("linux_arm64", "musl", "aarch64-linux-musl"),
    ("macos_arm64", "", "aarch64-macos-none"),
    ("macos_arm64", "none", "aarch64-macos-none"),
    ("wasip1_wasm32", "", "wasm32-wasi"),
    ("web_wasm32", "", "wasm32-freestanding"),
    ("windows_x86_64", "", "x86_64-windows-gnu"),
    ("windows_x86_64", "gnu", "x86_64-windows-gnu"),
    ("windows_x86_64", "none", "x86_64-windows-none"),
]

def zig_resolution_tests(name, size):
    """Declares one test per platform and ABI that checks the Zig target toolchain it resolves to."""
    cases = []
    for platform, abi, want in _CASES:
        case = "{}_{}".format(platform, abi or "default")
        label = "//tools/platforms:" + platform + ("_no_msvc" if platform.startswith("windows") else "")
        if abi or platform not in HOST_PLATFORMS:
            native.platform(name = "{}_{}_platform".format(name, case), constraint_values = PLATFORMS[platform]["constraints"] + (["//zig:abi_" + abi] if abi else []))
            label = ":{}_{}_platform".format(name, case)
        cases.append({"name": case, "subject": {"platform": label}, "test": {"want": want}})
    resolution_suite(name, _resolved, _forward, _test, cases, size)
