"""AppImage pin and name-rule coverage."""

load("//appimage/private:repos.bzl", "hub_build")
load("//appimage/private:validate.bzl", "appimage_name_errors")
load("//core/testing:build_text.bzl", "build_targets")
load("//core/testing:defs.bzl", "expect_equal", "expect_true", "load_tests")

visibility("private")

def _checks():
    checks = [
        expect_equal("hub exposes the " + arch + " runtime", build_targets(hub_build())["runtime_" + arch].kwargs["srcs"], ["runtime-" + arch])
        for arch in ["aarch64", "x86_64"]
    ]
    return checks + [
        expect_equal("matching names", appimage_name_errors("app", "app.desktop", "app.png"), []),
        expect_equal("svg icon", appimage_name_errors("app", "app.desktop", "app.svg"), []),
        expect_true("wrong desktop name", len(appimage_name_errors("app", "other.desktop", "app.png")) == 1),
        expect_true("wrong icon name", len(appimage_name_errors("app", "app.desktop", "other.png")) == 1),
    ]

appimage_metadata_tests = load_tests(_checks)
