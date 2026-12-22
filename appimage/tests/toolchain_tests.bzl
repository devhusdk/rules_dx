"""AppImage pin and name-rule coverage."""

load("//appimage/private:pins.bzl", "RUNTIMES")
load("//appimage/private:repos.bzl", "hub_build")
load("//appimage/private:validate.bzl", "appimage_name_errors")
load("//core/testing:defs.bzl", "expect_contains", "expect_equal", "expect_true", "load_tests")

visibility("private")

def _checks():
    checks = [
        check
        for arch in ["aarch64", "x86_64"]
        for check in [
            expect_contains(arch + " runtime url names the arch", RUNTIMES[arch]["urls"][0], arch),
            expect_contains("hub exposes the " + arch + " runtime", hub_build(), 'name = "runtime_%s",\n    srcs = ["runtime-%s"]' % (arch, arch)),
        ]
    ]
    return checks + [
        expect_true("arch digests differ", RUNTIMES["aarch64"]["sha256"] != RUNTIMES["x86_64"]["sha256"]),
        expect_equal("matching names", appimage_name_errors("app", "app.desktop", "app.png"), []),
        expect_equal("svg icon", appimage_name_errors("app", "app.desktop", "app.svg"), []),
        expect_true("wrong desktop name", len(appimage_name_errors("app", "other.desktop", "app.png")) == 1),
        expect_true("wrong icon name", len(appimage_name_errors("app", "app.desktop", "other.png")) == 1),
    ]

appimage_metadata_tests = load_tests(_checks)
