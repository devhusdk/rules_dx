"""macOS application selection coverage."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//apple/private/bundle:validate.bzl", "bundle_id_errors", "bundle_version_errors", "min_os_rejection", "min_os_version")
load("//apple/private/macos:app.bzl", "owner_relative_path")
load("//apple/private/macos:validate.bzl", "macos_app_errors", "macos_default_app", "macos_plugin_errors", "macos_target")
load("//core/modules:platforms.bzl", "MIN_OS_FLOOR")
load("//core/testing:defs.bzl", "actions_test", "expect_equal", "load_tests")

def _entry_warnings_impl(env, actions):
    compiles = [action for action in actions if action.mnemonic == "ObjcCompile"]
    asserts.true(env, len(compiles) > 0, "no ObjcCompile action")
    for action in compiles:
        for flag in ["-Werror", "-Wimplicit-retain-self"]:
            asserts.true(env, flag in action.argv, "{} is missing: {}".format(flag, " ".join(action.argv)))

entry_warnings_test = actions_test(_entry_warnings_impl)

visibility("private")

def _app(**kwargs):
    base = macos_default_app()
    fields = [
        "arch",
        "bundle_id",
        "entitlements",
        "entry",
        "frameworks",
        "library",
        "min_os",
        "plugins",
        "provisioning_profile",
        "resources",
        "srcs",
        "version",
    ]
    values = {key: kwargs.get(key, getattr(base, key)) for key in fields}
    defaults = {
        "bundle_id": "com.example.ledger",
        "library": "//ledger:ledger_rust",
        "srcs": ["main.m"],
        "version": "1.0",
    }
    for key, value in defaults.items():
        if key not in kwargs:
            values[key] = value
    return struct(**values)

def _app_checks():
    checks = []
    checks.append(expect_equal("clean app has no errors", macos_app_errors(_app()), []))
    checks.append(expect_equal("min_os above the floor is clean", macos_app_errors(_app(min_os = {"macos": "15.0"})), []))
    checks.append(expect_equal("an app without min_os builds for the floor", min_os_version("macos", {}), MIN_OS_FLOOR["macos"]))
    checks.append(expect_equal("min_os sets the version an app builds for", min_os_version("macos", {"macos": "15"}), "15.0"))
    checks.append(expect_equal(
        "a min_os that is not a dict is rejected with the target",
        [
            min_os_rejection(kind, "t", min_os)
            for kind, min_os in [
                ("apple_macos_app", "15.0"),
                ("apple_ios_app_test", None),
                ("apple_ios_app_test", {"ios": "18.0"}),
            ]
        ],
        [
            "apple_macos_app //apple/tests:t is invalid: min_os takes a dict of OS names to versions, not a string.",
            "apple_ios_app_test //apple/tests:t is invalid: min_os takes a dict of OS names to versions, not a NoneType.",
            None,
        ],
    ))
    checks.append(expect_equal(
        "empty bundle id fails",
        macos_app_errors(_app(bundle_id = "")),
        bundle_id_errors("apple_macos_app", ""),
    ))
    checks.append(expect_equal(
        "flat bundle id fails",
        macos_app_errors(_app(bundle_id = "ledger")),
        ["apple_macos_app: bundle_id 'ledger' is not reverse-DNS: want like 'com.example.app'"],
    ))
    checks.append(expect_equal(
        "freeform version fails",
        macos_app_errors(_app(version = "one")),
        bundle_version_errors("apple_macos_app", "one"),
    ))
    checks.append(expect_equal(
        "no srcs, entry or library fails",
        macos_app_errors(_app(library = "", srcs = [])),
        ["apple_macos_app: srcs, entry or library is required; pass the native entry point, a Swift @main module or a Rust static library"],
    ))
    checks.append(expect_equal(
        "entry alone is clean",
        macos_app_errors(_app(entry = "//ledger:ledger_main", library = "", srcs = [])),
        [],
    ))
    checks.append(expect_equal(
        "srcs and entry fails",
        macos_app_errors(_app(entry = "//ledger:ledger_main")),
        ["apple_macos_app: set srcs or entry for the app entry point, not both"],
    ))
    checks.append(expect_equal("srcs alone is clean", macos_app_errors(_app(library = "")), []))
    checks.append(expect_equal(
        "freeform min_os fails",
        macos_app_errors(_app(min_os = {"macos": "sonoma"})),
        ["apple_macos_app: min_os macos \"sonoma\" is not a version string such as \"14.0\""],
    ))
    checks.append(expect_equal(
        "min_os of another OS fails",
        macos_app_errors(_app(min_os = {"ios": "18.0"})),
        ["apple_macos_app: min_os names ios: use macos"],
    ))
    checks.append(expect_equal(
        "min_os below the floor fails",
        macos_app_errors(_app(min_os = {"macos": "13.0"})),
        ["apple_macos_app: min_os macos 13.0 is below 14.0"],
    ))
    checks.append(expect_equal(
        "x86_64 fails",
        macos_app_errors(_app(arch = "x86_64")),
        ["apple_macos_app: arch 'x86_64' is outside macos: want arm64"],
    ))
    checks.append(expect_equal(
        "provisioning profile fails",
        macos_app_errors(_app(provisioning_profile = "ledger.provisionprofile")),
        ["apple_macos_app: building signs ad hoc only; signing is a separate operation"],
    ))
    checks.append(expect_equal(
        "entitlements fail",
        macos_app_errors(_app(entitlements = "ledger.entitlements")),
        ["apple_macos_app: building signs ad hoc only; signing is a separate operation"],
    ))
    checks.append(expect_equal("an app moves to macos_arm64", macos_target(["macos_arm64"]), ["macos_arm64"]))
    checks.append(expect_equal("an app moves to a platform of your own", macos_target(["@@//:mac"]), ["@@//:mac"]))
    for platforms in [[], ["macos_x86_64"], ["ios_arm64"], ["macos_arm64", "linux_x86_64"]]:
        checks.append(expect_equal("an app stays in place for platforms {}".format(platforms), macos_target(platforms), []))
    checks.append(expect_equal("named plugins are clean", macos_plugin_errors(["Share.appex", "Helper.xpc"]), []))
    checks.append(expect_equal(
        "empty plugin fails",
        macos_plugin_errors(["Share.appex", ""]),
        ["apple_macos_app: plugin names must not be empty"],
    ))
    checks.append(expect_equal(
        "repeated plugin fails",
        macos_plugin_errors(["Share.appex", "Share.appex"]),
        ["apple_macos_app: plugin 'Share.appex' is listed twice"],
    ))
    checks.append(expect_equal(
        "plugin errors reach the app",
        macos_app_errors(_app(plugins = [""])),
        ["apple_macos_app: plugin names must not be empty"],
    ))
    checks.append(expect_equal("same package path is stripped", owner_relative_path("pkg/x/Foo.bundle/a", "pkg"), "x/Foo.bundle/a"))
    checks.append(expect_equal("external repo path is stripped", owner_relative_path("../repo+/pkg/f", "pkg"), "f"))
    checks.append(expect_equal("root package path is kept", owner_relative_path("f", ""), "f"))
    checks.append(expect_equal("other package is not stripped", owner_relative_path("other/f", "pkg"), "other/f"))
    return checks

apple_macos_app_tests = load_tests(_app_checks)
