"""Apple iOS pin and selection coverage."""

load("@apple_support//configs:platforms.bzl", "APPLE_PLATFORMS_CONSTRAINTS")
load("//apple/private/ios:validate.bzl", "ios_platform_errors")
load("//cc/private/toolchain:apple_platforms.bzl", "APPLE_PLATFORMS", "apple_constraints")
load("//core/testing:defs.bzl", "expect_equal", "load_tests")

visibility("private")

_MACOS = Label("@apple_support//platforms:macos_arm64")

def _ios_checks():
    checks = []
    checks.append(expect_equal("supported platform is clean", ios_platform_errors("apple_ios_app", ["ios_arm64"]), []))
    checks.append(expect_equal(
        "unsupported platform fails",
        ios_platform_errors("apple_ios_app", [str(_MACOS)]),
        ["apple_ios_app: platforms takes one of ios_arm64, ios_sim_arm64, ios_sim_x86_64"],
    ))
    checks.append(expect_equal(
        "no platforms fails",
        ios_platform_errors("apple_ios_app", []),
        ["apple_ios_app: platforms takes exactly one iOS platform, got 0"],
    ))
    checks.append(expect_equal(
        "two platforms fail",
        ios_platform_errors("apple_ios_app", ["ios_arm64", "ios_sim_arm64"]),
        ["apple_ios_app: platforms takes exactly one iOS platform, got 2"],
    ))
    checks.append(expect_equal("the C toolchain hub names the platforms of apple_support", sorted(APPLE_PLATFORMS.keys()), sorted(APPLE_PLATFORMS_CONSTRAINTS.keys())))
    for arch, constraints in APPLE_PLATFORMS_CONSTRAINTS.items():
        checks.append(expect_equal("the C toolchain hub constrains " + arch + " as apple_support does", apple_constraints(arch), [str(constraint) for constraint in constraints]))
    return checks

apple_ios_tests = load_tests(_ios_checks)
