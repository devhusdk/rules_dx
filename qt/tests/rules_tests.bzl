"""Unit and analysis tests for the Qt rules."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("@dx_platforms//:host.bzl", "HOST")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//cc/private:clang_syntax.bzl", "ClangSyntaxInfo", "clang_syntax_aspect")
load("//core:failure_test.bzl", "failure_test_rule")
load("//core:msvc_crt.bzl", "DxMsvcCrtInfo", "dx_msvc_crt_aspect")
load("//core:platform_analysistest.bzl", "platform_analysistest")
load("//core:platform_key.bzl", "platform_constraints")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load("//core/quality:native_config.bzl", "DxClangTidyProfileInfo")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//qt:defs.bzl", "qt_cc_library")
load("//qt/private:bundle.bzl", "QT_CONF", "qt_bundle_members", "qt_display_rejection", "qt_plugins_rejection", "qt_runtime_members")
load("//qt/private:cells.bzl", "qt_consumer_identity")
load("//qt/private:defs.bzl", "QT_BUNDLE_MACOS_RUNPATH", "qt_library_stem")
load("//qt/private:platform.bzl", "QT_PLATFORMS", "qt_host_cell", "qt_platform_labels", "qt_platform_settings", "qt_platforms")
load("//qt/private:providers.bzl", "QtInfo")
load("//qt/private:text.bzl", "qt_framework_path", "qt_identifier", "qt_module_path", "qt_package_path", "qt_qmldir", "qt_qrc")
load("//qt/private:validate.bzl", "qt_uri_error")
load("//qt/private/toolchain:pins.bzl", "CELLS", "RUNTIME_PLUGINS")
load("//tools/platforms:defs.bzl", "HOST_PLATFORM")

visibility("private")

_TARGET_COMPILER = str(Label("//cc:target_compiler"))

_FEATURES = "//command_line_option:features"

def _on_hosts(hosts):
    return platform_constraints(HOST) if HOST in hosts else ["@platforms//:incompatible"]

_HOST_COMPATIBLE_WITH = _on_hosts(QT_PLATFORMS)

_LINUX = _on_hosts(["linux_arm64", "linux_x86_64"])

_LINUX_X86_64 = _on_hosts(["linux_x86_64"])

_MACOS_ARM64 = _on_hosts(["macos_arm64"])

_WINDOWS = _on_hosts([cell for cell in QT_PLATFORMS if cell.startswith("windows_")])

_HOST_SETTINGS = {"//command_line_option:platforms": QT_PLATFORMS[HOST]} if HOST in QT_PLATFORMS else {}

_failure_test = failure_test_rule(_HOST_SETTINGS)

def _host_test(impl, config_settings = {}, **kwargs):
    return platform_analysistest(impl, config_settings = _HOST_SETTINGS | config_settings, **kwargs)

def _shared_target_names(labels):
    owners = {}
    for label in labels:
        owners.setdefault(label.name, {})[str(label)] = True
    return sorted([name for name, labels_of_name in owners.items() if len(labels_of_name) > 1])

def _system_includes(argv):
    found = []
    for i, arg in enumerate(argv):
        for flag in ["-isystem", "/external:I"]:
            if arg == flag:
                found += argv[i + 1:i + 2]
            elif arg.startswith(flag):
                found.append(arg.removeprefix(flag))
    return found

def _unit_checks():
    return [
        expect_equal("system includes as one or two arguments", _system_includes(["-Ia", "-isystem", "b", "-isystemc", "/external:Id", "/external:W0", "/external:I", "e"]), ["b", "c", "d", "e"]),
        expect_equal("host cell linux x86_64", qt_host_cell(platform_constraints("linux_x86_64")), "linux_x86_64"),
        expect_equal("host cell macos aarch64", qt_host_cell(["@platforms//cpu:aarch64", "@platforms//os:osx"]), "macos_arm64"),
        expect_equal("host cell unqualified os", qt_host_cell(["@platforms//os:freebsd", "@platforms//cpu:x86_64"]), ""),
        expect_equal("platforms attribute wins", qt_platforms(struct(platforms = [Label("//tools/platforms:macos_arm64")]), True, "linux_x86_64"), [str(Label("//tools/platforms:macos_arm64"))]),
        expect_equal("a name takes its Qt platform", qt_platform_labels(["linux_x86_64", "macos_arm64"]), [QT_PLATFORMS["linux_x86_64"], str(Label("//tools/platforms:macos_arm64"))]),
        expect_equal("non-host build keeps", qt_platforms(struct(platforms = []), False, "linux_x86_64"), []),
        expect_equal("host build takes the host cell", qt_platforms(struct(platforms = []), True, "windows_x86_64"), [QT_PLATFORMS["windows_x86_64"]]),
        expect_equal("host without a cell keeps", qt_platforms(struct(platforms = []), True, ""), []),
        expect_equal("macos host build takes the shared platform", qt_platforms(struct(platforms = []), True, "macos_arm64"), [str(Label("//tools/platforms:macos_arm64"))]),
        expect_equal("platforms a build reaches have distinct target names", _shared_target_names([Label(p) for p in QT_PLATFORMS.values()] + [Label("//tools/platforms:" + name) for name in HOST_PLATFORMS] + [HOST_PLATFORM]), []),
        expect_equal("windows qt platform builds with msvc", qt_platform_settings({_TARGET_COMPILER: "", _FEATURES: []}, [QT_PLATFORMS["windows_x86_64"]]), {_TARGET_COMPILER: "msvc", _FEATURES: []}),
        expect_equal("linux qt platform keeps compiler", qt_platform_settings({_TARGET_COMPILER: "gcc", _FEATURES: []}, [QT_PLATFORMS["linux_x86_64"]]), {_TARGET_COMPILER: "gcc", _FEATURES: []}),
        expect_equal("current platform keeps compiler", qt_platform_settings({_TARGET_COMPILER: "clang", _FEATURES: []}, []), {_TARGET_COMPILER: "clang", _FEATURES: []}),
        expect_equal("qt platform restores static cpp runtimes", qt_platform_settings({_TARGET_COMPILER: "", _FEATURES: ["a", "-static_link_cpp_runtimes", "b"]}, []), {_TARGET_COMPILER: "", _FEATURES: ["a", "b"]}),
        expect_equal("unknown plugins are rejected with the target", qt_plugins_rejection("k", "t", ["nope"] + RUNTIME_PLUGINS.keys()), "k //qt/tests:t has unknown plugins nope; use " + " or ".join(sorted(RUNTIME_PLUGINS.keys())) + "."),
        expect_equal("only a Linux display platform is accepted", [qt_display_rejection("k", "t", display) for display in [["cocoa"], ["wayland", "xcb"]]], ["k //qt/tests:t has unknown display cocoa; use wayland or xcb.", None]),
        expect_equal("known plugins are accepted", qt_plugins_rejection("k", "t", RUNTIME_PLUGINS.keys()), None),
        expect_equal("consumer identity linux_arm64", qt_consumer_identity("linux_arm64"), struct(arch = "aarch64", os = "linux", min_runtime = "glibc-2.39")),
        expect_equal("consumer identity linux_x86_64", qt_consumer_identity("linux_x86_64"), struct(arch = "x86_64", os = "linux", min_runtime = "glibc-2.34")),
        expect_equal("consumer identity macos_arm64", qt_consumer_identity("macos_arm64"), struct(arch = "aarch64", os = "macos", min_runtime = "macos-14.4")),
        expect_equal("library stem linux", qt_library_stem("libQt6Gui.so.6"), "Qt6Gui"),
        expect_equal("library stem linux plugin", qt_library_stem("libqoffscreen.so"), "qoffscreen"),
        expect_equal("library stem macos plugin", qt_library_stem("libqoffscreen.dylib"), "qoffscreen"),
        expect_equal("library stem framework", qt_library_stem("QtGui"), "QtGui"),
        expect_equal("library stem windows", qt_library_stem("Qt6Gui.dll"), "Qt6Gui"),
        expect_equal("library stem windows plugin", qt_library_stem("qoffscreen.dll"), "qoffscreen"),
        expect_equal("library stem skips other files", qt_library_stem("qt.conf"), None),
        expect_equal("module path", qt_module_path("Org.Example.Tally"), "Org/Example/Tally"),
        expect_equal("framework path", qt_framework_path("../dx_qt/lib/QtCore.framework/Versions/A/QtCore"), "QtCore.framework/Versions/A/QtCore"),
        expect_equal("framework path skips plain libraries", qt_framework_path("_solib_k8/libQt6Core.so.6"), None),
        expect_equal(
            "qmldir with types",
            qt_qmldir("Tally", "tally.qmltypes", [("Main", "1.0", "Main.qml"), ("Badge", "1.0", "parts/Badge.qml")]),
            "module Tally\ntypeinfo tally.qmltypes\nprefer :/qt/qml/Tally/\nMain 1.0 Main.qml\nBadge 1.0 parts/Badge.qml\n",
        ),
        expect_equal(
            "qmldir without C++ types",
            qt_qmldir("A.B", "", []),
            "module A.B\nprefer :/qt/qml/A/B/\n",
        ),
        expect_equal(
            "qmldir with dependencies",
            qt_qmldir("A", "a.qmltypes", [], ["QtQml.Models", "QtQuick"]),
            "module A\ntypeinfo a.qmltypes\nprefer :/qt/qml/A/\ndepends QtQml.Models\ndepends QtQuick\n",
        ),
        expect_equal(
            "qrc escapes markup",
            qt_qrc("/p&q", [("a<b>.txt", "../x/a<b>.txt")]),
            "<RCC>\n  <qresource prefix=\"/p&amp;q\">\n    <file alias=\"a&lt;b&gt;.txt\">../x/a&lt;b&gt;.txt</file>\n  </qresource>\n</RCC>\n",
        ),
        expect_equal("identifier for main", qt_identifier(Label("//qt/tests/fixtures/qt-app:tally")), "qt_pqt_stests_sfixtures_sqt_dapp_ptally"),
        expect_equal("identifier splits package and name", qt_identifier(Label("//a/b:c")) != qt_identifier(Label("//a:b_c")), True),
        expect_equal("identifier splits dash and underscore", qt_identifier(Label("//qt-app:x")) != qt_identifier(Label("//qt_app:x")), True),
        expect_equal("uri accepted", qt_uri_error("Org.Example_2.Tally"), ""),
        expect_equal("uri digit rejected", qt_uri_error("1Bad"), "uri '1Bad' segment '1Bad' must start with a letter"),
        expect_equal("uri dash rejected", qt_uri_error("Bad-Name"), "uri 'Bad-Name' segment 'Bad-Name' holds '-'"),
        expect_equal("uri empty rejected", qt_uri_error(""), "uri must not be empty"),
        expect_equal("main package path", qt_package_path("app/ui/Main.qml", "app"), "ui/Main.qml"),
        expect_equal("external package path", qt_package_path("../+ext+x/app/Main.qml", "app"), "Main.qml"),
        expect_equal("root package path", qt_package_path("Main.qml", ""), "Main.qml"),
        expect_equal("outside package", qt_package_path("other/Main.qml", "app"), None),
        expect_equal(
            "bundle members",
            qt_bundle_members(
                "//qt/tests:t",
                [
                    "app/tasks",
                    "_solib_k8/qt/libQt6Core.so.6",
                    "../qt/lib/libQt6Core.so.6",
                    "../qt/lib/libQt6Core.so",
                    "_solib_k8/llvm/libunwind.so",
                    "../qt/lib/libQt6Gui.so.6",
                    "../qt/lib/libicuuc.so.73",
                    "../qt/lib/libQt6Network.so.6",
                    "../qt/qml/builtins.qmltypes",
                    "../qt/qml/QML/qmldir",
                    "../qt/qml/QtQml/qmldir",
                    "../qt/qml/QtQml/libqmlplugin.so",
                    "../qt/qml/QtQml/Models/qmldir",
                    "../qt/qml/QtQuick/qmldir",
                ],
                ["../qt/licenses/qt/LGPL-3.0-only.txt"],
                ["QML", "QtQml"],
                CELLS["linux_x86_64"].needs,
            ),
            [
                ("lib/libQt6Core.so.6", "../qt/lib/libQt6Core.so.6"),
                ("lib/libQt6Network.so.6", "../qt/lib/libQt6Network.so.6"),
                ("lib/libicuuc.so.73", "../qt/lib/libicuuc.so.73"),
                ("lib/libunwind.so", "_solib_k8/llvm/libunwind.so"),
                ("licenses/qt/LGPL-3.0-only.txt", "../qt/licenses/qt/LGPL-3.0-only.txt"),
                ("qml/QML/qmldir", "../qt/qml/QML/qmldir"),
                ("qml/QtQml/Models/qmldir", "../qt/qml/QtQml/Models/qmldir"),
                ("qml/QtQml/libqmlplugin.so", "../qt/qml/QtQml/libqmlplugin.so"),
                ("qml/QtQml/qmldir", "../qt/qml/QtQml/qmldir"),
            ],
        ),
        expect_equal(
            "macos bundle members",
            qt_bundle_members(
                "//qt/tests:t",
                [
                    "app/tasks",
                    "app/qt_frameworks/QtGui.framework/Versions/A/QtGui",
                    "../qt/lib/QtCore.framework/Versions/A/QtCore",
                    "../qt/lib/QtDBus.framework/Versions/A/QtDBus",
                    "../qt/lib/QtGui.framework/Versions/A/QtGui",
                    "../qt/lib/QtNetwork.framework/Versions/A/QtNetwork",
                    "../qt/lib/QtSql.framework/Versions/A/QtSql",
                    "../qt/plugins/tls/libqcertonlybackend.dylib",
                ],
                [],
                [],
                CELLS["macos_arm64"].needs,
            ),
            [
                ("lib/QtCore.framework/Versions/A/QtCore", "../qt/lib/QtCore.framework/Versions/A/QtCore"),
                ("lib/QtDBus.framework/Versions/A/QtDBus", "../qt/lib/QtDBus.framework/Versions/A/QtDBus"),
                ("lib/QtGui.framework/Versions/A/QtGui", "../qt/lib/QtGui.framework/Versions/A/QtGui"),
                ("lib/QtNetwork.framework/Versions/A/QtNetwork", "../qt/lib/QtNetwork.framework/Versions/A/QtNetwork"),
                ("plugins/tls/libqcertonlybackend.dylib", "../qt/plugins/tls/libqcertonlybackend.dylib"),
            ],
        ),
        expect_equal(
            "bundle root package licenses",
            qt_bundle_members("//qt/tests:t", ["app/tool"], ["licenses/fmt/LICENSE", "fake_pkg/licenses/zlib/LICENSE"], [], CELLS["linux_x86_64"].needs),
            [("licenses/fmt/LICENSE", "licenses/fmt/LICENSE"), ("licenses/zlib/LICENSE", "fake_pkg/licenses/zlib/LICENSE")],
        ),
        expect_equal(
            "bundle stages macos frameworks",
            qt_bundle_members(
                "//qt/tests:t",
                [
                    "app/tool",
                    "app/frames/QtGui.framework/Versions/A/QtGui",
                    "../qt/lib/QtGui.framework/Versions/A/QtGui",
                    "../qt/lib/QtCore.framework/Versions/A/QtCore",
                    "../qt/lib/QtNetwork.framework/Versions/A/QtNetwork",
                    "../qt/plugins/platforms/libqoffscreen.dylib",
                ],
                [],
                [],
                struct(
                    library = {"QtGui.framework": ["QtCore.framework"]},
                    plugin = {},
                    runtime_plugin = {"platforms/libqoffscreen.dylib": ["QtGui.framework"]},
                ),
            ),
            [
                ("lib/QtCore.framework/Versions/A/QtCore", "../qt/lib/QtCore.framework/Versions/A/QtCore"),
                ("lib/QtGui.framework/Versions/A/QtGui", "../qt/lib/QtGui.framework/Versions/A/QtGui"),
                ("plugins/platforms/libqoffscreen.dylib", "../qt/plugins/platforms/libqoffscreen.dylib"),
            ],
        ),
        expect_equal(
            "bundle skips framework headers and stages the cocoa plugin",
            qt_bundle_members(
                "//qt/tests:t",
                [
                    "app/tool",
                    "../qt/lib/QtCore.framework/Headers/qglobal.h",
                    "../qt/lib/QtCore.framework/Versions/A/Headers/qglobal.h",
                    "../qt/lib/QtCore.framework/Versions/A/QtCore",
                    "../qt/lib/QtGui.framework/Versions/A/Headers/qwindow.h",
                    "../qt/lib/QtGui.framework/Versions/A/QtGui",
                    "../qt/plugins/platforms/libqcocoa.dylib",
                ],
                [],
                [],
                CELLS["macos_arm64"].needs,
            ),
            [
                ("lib/QtCore.framework/Versions/A/QtCore", "../qt/lib/QtCore.framework/Versions/A/QtCore"),
                ("lib/QtGui.framework/Versions/A/QtGui", "../qt/lib/QtGui.framework/Versions/A/QtGui"),
                ("plugins/platforms/libqcocoa.dylib", "../qt/plugins/platforms/libqcocoa.dylib"),
            ],
        ),
        expect_equal(
            "bundle stages linked macos dylibs",
            qt_bundle_members(
                "//qt/tests:t",
                [
                    "app/tool",
                    "app/_solib_darwin_arm64/libapp_Smodel_Slibmodel_Uupstream.dylib",
                    "app/_solib_darwin_arm64/libapp_Sui_Slibui_Uupstream.dylib",
                    "../qt/lib/QtCore.framework/Versions/A/QtCore",
                ],
                [],
                [],
                CELLS["macos_arm64"].needs,
            ),
            [
                ("lib/libapp_Smodel_Slibmodel_Uupstream.dylib", "app/_solib_darwin_arm64/libapp_Smodel_Slibmodel_Uupstream.dylib"),
                ("lib/libapp_Sui_Slibui_Uupstream.dylib", "app/_solib_darwin_arm64/libapp_Sui_Slibui_Uupstream.dylib"),
            ],
        ),
        expect_equal(
            "bundle stages windows dlls",
            qt_bundle_members(
                "//qt/tests:t",
                [
                    "app/tool.exe",
                    "app/Qt6Gui.dll",
                    "../qt/bin/Qt6Gui.dll",
                    "../qt/bin/Qt6Core.dll",
                    "../qt/bin/Qt6Network.dll",
                    "../qt/lib/Qt6Gui.lib",
                    "../qt/plugins/platforms/qoffscreen.dll",
                ],
                [],
                [],
                struct(
                    library = {"Qt6Gui.dll": ["Qt6Core.dll", "KERNEL32.dll"]},
                    plugin = {},
                    runtime_plugin = {"platforms/qoffscreen.dll": ["Qt6Gui.dll"]},
                ),
            ),
            [
                ("bin/Qt6Core.dll", "../qt/bin/Qt6Core.dll"),
                ("bin/Qt6Gui.dll", "../qt/bin/Qt6Gui.dll"),
                ("plugins/platforms/qoffscreen.dll", "../qt/plugins/platforms/qoffscreen.dll"),
            ],
        ),
        expect_equal(
            "runtime members of a windows bundle",
            qt_runtime_members(["bin/Qt6Core.dll", "plugins/platforms/qoffscreen.dll", "lib/libQt6Core.so.6", "resources/bin/x.dll"]),
            ["bin/Qt6Core.dll"],
        ),
        expect_equal("qt.conf points at resources", QT_CONF, "[Paths]\nPrefix = resources\n"),
        expect_equal(
            "bundle without linked windows dlls",
            qt_bundle_members("//qt/tests:t", ["app/tool.exe", "../qt/bin/Qt6Core.dll", "../qt/bin/Qt6Gui.dll"], [], [], struct(library = {}, plugin = {}, runtime_plugin = {})),
            [],
        ),
        expect_equal(
            "bundle without QML",
            qt_bundle_members("//qt/tests:t", ["app/tool", "_solib_k8/qt/libQt6Core.so.6", "../qt/lib/libQt6Core.so.6", "../qt/lib/libQt6Gui.so.6"], [], [], CELLS["linux_x86_64"].needs),
            [("lib/libQt6Core.so.6", "../qt/lib/libQt6Core.so.6")],
        ),
        expect_equal(
            "bundle with Gui",
            qt_bundle_members(
                "//qt/tests:t",
                [
                    "app/viewer",
                    "_solib_k8/qt/libQt6Gui.so.6",
                    "../qt/lib/libQt6Gui.so.6",
                    "../qt/lib/libQt6Core.so.6",
                    "../qt/lib/libX11.so.6",
                    "../qt/lib/libxkbcommon.so.0",
                    "../qt/lib/libQt6XcbQpa.so.6",
                    "../qt/plugins/platforms/libqoffscreen.so",
                    "../qt/fonts/fonts.conf",
                    "../qt/fonts/DejaVuSans.ttf",
                ],
                [],
                [],
                CELLS["linux_x86_64"].needs,
            ),
            [
                ("fonts/DejaVuSans.ttf", "../qt/fonts/DejaVuSans.ttf"),
                ("fonts/fonts.conf", "../qt/fonts/fonts.conf"),
                ("lib/libQt6Core.so.6", "../qt/lib/libQt6Core.so.6"),
                ("lib/libQt6Gui.so.6", "../qt/lib/libQt6Gui.so.6"),
                ("lib/libX11.so.6", "../qt/lib/libX11.so.6"),
                ("lib/libxkbcommon.so.0", "../qt/lib/libxkbcommon.so.0"),
                ("plugins/platforms/libqoffscreen.so", "../qt/plugins/platforms/libqoffscreen.so"),
            ],
        ),
        expect_equal(
            "bundle with display plugins",
            qt_bundle_members(
                "//qt/tests:t",
                [
                    "app/viewer",
                    "_solib_k8/qt/libQt6Gui.so.6",
                    "../qt/lib/libQt6Gui.so.6",
                    "../qt/lib/libQt6Core.so.6",
                    "../qt/lib/libQt6WaylandClient.so.6",
                    "../qt/lib/libQt6XcbQpa.so.6",
                    "../qt/lib/libxcb.so.1",
                    "../qt/lib/libxcb-cursor.so.0",
                    "../qt/lib/libxcb-glx.so.0",
                    "../qt/lib/libxcb-image.so.0",
                    "../qt/lib/libxcb-render.so.0",
                    "../qt/lib/libxcb-render-util.so.0",
                    "../qt/lib/libxcb-shm.so.0",
                    "../qt/lib/libxcb-util.so.1",
                    "../qt/lib/libxcb-xkb.so.1",
                    "../qt/lib/libwayland-client.so.0",
                    "../qt/lib/libwayland-cursor.so.0",
                    "../qt/lib/libffi.so.8",
                    "../qt/plugins/platforms/libqxcb.so",
                    "../qt/plugins/xcbglintegrations/libqxcb-egl-integration.so",
                    "../qt/plugins/xcbglintegrations/libqxcb-glx-integration.so",
                    "../qt/plugins/platforms/libqwayland.so",
                    "../qt/plugins/wayland-shell-integration/libxdg-shell.so",
                    "../qt/plugins/wayland-shell-integration/libwl-shell-plugin.so",
                ],
                [],
                [],
                CELLS["linux_x86_64"].needs,
            ),
            [
                ("lib/libQt6Core.so.6", "../qt/lib/libQt6Core.so.6"),
                ("lib/libQt6Gui.so.6", "../qt/lib/libQt6Gui.so.6"),
                ("lib/libQt6WaylandClient.so.6", "../qt/lib/libQt6WaylandClient.so.6"),
                ("lib/libQt6XcbQpa.so.6", "../qt/lib/libQt6XcbQpa.so.6"),
                ("lib/libffi.so.8", "../qt/lib/libffi.so.8"),
                ("lib/libwayland-client.so.0", "../qt/lib/libwayland-client.so.0"),
                ("lib/libwayland-cursor.so.0", "../qt/lib/libwayland-cursor.so.0"),
                ("lib/libxcb-cursor.so.0", "../qt/lib/libxcb-cursor.so.0"),
                ("lib/libxcb-glx.so.0", "../qt/lib/libxcb-glx.so.0"),
                ("lib/libxcb-image.so.0", "../qt/lib/libxcb-image.so.0"),
                ("lib/libxcb-render-util.so.0", "../qt/lib/libxcb-render-util.so.0"),
                ("lib/libxcb-render.so.0", "../qt/lib/libxcb-render.so.0"),
                ("lib/libxcb-shm.so.0", "../qt/lib/libxcb-shm.so.0"),
                ("lib/libxcb-util.so.1", "../qt/lib/libxcb-util.so.1"),
                ("lib/libxcb-xkb.so.1", "../qt/lib/libxcb-xkb.so.1"),
                ("lib/libxcb.so.1", "../qt/lib/libxcb.so.1"),
                ("plugins/platforms/libqwayland.so", "../qt/plugins/platforms/libqwayland.so"),
                ("plugins/platforms/libqxcb.so", "../qt/plugins/platforms/libqxcb.so"),
                ("plugins/wayland-shell-integration/libxdg-shell.so", "../qt/plugins/wayland-shell-integration/libxdg-shell.so"),
                ("plugins/xcbglintegrations/libqxcb-egl-integration.so", "../qt/plugins/xcbglintegrations/libqxcb-egl-integration.so"),
                ("plugins/xcbglintegrations/libqxcb-glx-integration.so", "../qt/plugins/xcbglintegrations/libqxcb-glx-integration.so"),
            ],
        ),
        expect_equal(
            "a lone xcb glx library is not staged without a plugin that needs it",
            qt_bundle_members(
                "//qt/tests:t",
                [
                    "app/viewer",
                    "../qt/lib/libQt6Gui.so.6",
                    "../qt/lib/libxcb-glx.so.0",
                    "../qt/plugins/platforms/libqoffscreen.so",
                ],
                [],
                [],
                CELLS["linux_x86_64"].needs,
            ),
            [
                ("lib/libQt6Gui.so.6", "../qt/lib/libQt6Gui.so.6"),
                ("plugins/platforms/libqoffscreen.so", "../qt/plugins/platforms/libqoffscreen.so"),
            ],
        ),
        expect_equal(
            "bundle with runtime plugins",
            qt_bundle_members(
                "//qt/tests:t",
                [
                    "app/viewer",
                    "_solib_k8/qt/libQt6Core.so.6",
                    "../qt/lib/libQt6Core.so.6",
                    "../qt/lib/libQt6DBus.so.6",
                    "../qt/lib/libQt6Gui.so.6",
                    "../qt/lib/libQt6Network.so.6",
                    "../qt/plugins/imageformats/libqjpeg.so",
                    "../qt/plugins/platformthemes/libqgtk3.so",
                    "../qt/plugins/platformthemes/libqxdgdesktopportal.so",
                    "../qt/plugins/tls/libqopensslbackend.so",
                ],
                [],
                [],
                CELLS["linux_x86_64"].needs,
            ),
            [
                ("lib/libQt6Core.so.6", "../qt/lib/libQt6Core.so.6"),
                ("lib/libQt6DBus.so.6", "../qt/lib/libQt6DBus.so.6"),
                ("lib/libQt6Gui.so.6", "../qt/lib/libQt6Gui.so.6"),
                ("lib/libQt6Network.so.6", "../qt/lib/libQt6Network.so.6"),
                ("plugins/imageformats/libqjpeg.so", "../qt/plugins/imageformats/libqjpeg.so"),
                ("plugins/platformthemes/libqxdgdesktopportal.so", "../qt/plugins/platformthemes/libqxdgdesktopportal.so"),
                ("plugins/tls/libqopensslbackend.so", "../qt/plugins/tls/libqopensslbackend.so"),
            ],
        ),
    ]

def _basenames(files):
    return sorted([f.basename for f in files])

def _module_test_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    sources = target[QualitySourcesInfo].direct_sources
    owned = {key: _basenames(sources[key].to_list()) for key in sources}
    asserts.equals(env, {"c": ["counter.h"], "cpp": ["counter.cc"], "qml": ["Badge.qml", "Main.qml"]}, owned)
    paths = [f.short_path for f in target[DefaultInfo].files.to_list()]
    for want in ["tally_qml/Tally/qmldir", "tally_qml/Tally/tally.qmltypes", "tally_qml/Tally/Main.qml", "tally_qml/Tally/Badge.qml"]:
        asserts.true(env, "qt/tests/fixtures/qt_app/tally/" + want in paths, "missing " + want + " in " + str(paths))
    asserts.equals(env, ["tally_metatypes.json"], _basenames(target[QtInfo].metatypes.to_list()))
    asserts.true(env, CcInfo in target, "CcInfo is not forwarded")
    return analysistest.end(env)

_module_test = _host_test(_module_test_impl)

def _owned_test_impl(ctx):
    env = analysistest.begin(ctx)
    sources = analysistest.target_under_test(env)[QualitySourcesInfo].direct_sources
    asserts.equals(env, ctx.attr.owned, _basenames([f for files in sources.values() for f in files.to_list()]))
    return analysistest.end(env)

_owned_test = _host_test(_owned_test_impl, attrs = {"owned": attr.string_list(doc = "The names of the files the target checks.")})

def _platforms_test_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.equals(env, sorted(QT_PLATFORMS.values()), sorted([str(p.label) for p in ctx.attr._qt_platforms]))
    return analysistest.end(env)

_platforms_test = analysistest.make(_platforms_test_impl, attrs = {
    "_qt_platforms": attr.label_list(default = [Label(p) for p in QT_PLATFORMS.values()], providers = [platform_common.PlatformInfo]),
})

def _rust_module_test_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    asserts.equals(env, {}, {key: value for key, value in target[QualitySourcesInfo].direct_sources.items() if value.to_list()})
    paths = [f.short_path for f in target[DefaultInfo].files.to_list()]
    for want in ["model_qml/Ledger/Model/qmldir", "model_qml/Ledger/Model/model.qmltypes"]:
        asserts.true(env, "qt/tests/fixtures/qt_rust/model/" + want in paths, "missing " + want + " in " + str(paths))
    asserts.equals(env, ["model_metatypes.json"], _basenames(target[QtInfo].metatypes.to_list()))
    asserts.true(env, CcInfo in target, "CcInfo is not forwarded")
    for linker_input in target[CcInfo].linking_context.linker_inputs.to_list():
        owner = str(linker_input.owner)
        for library in linker_input.libraries:
            if "model_upstream" in owner:
                asserts.equals(env, None, library.dynamic_library, "model_upstream links as a dylib: " + owner)
        for flag in linker_input.user_link_flags:
            asserts.false(env, "dynamic_lookup" in flag, "dynamic_lookup flag on " + owner)
    return analysistest.end(env)

_rust_module_test = _host_test(_rust_module_test_impl)

def _rust_crate_checked_test_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.true(env, analysistest.target_under_test(env)[DefaultInfo].files.to_list(), "the Rust crate is not linted on the host platform")
    return analysistest.end(env)

_rust_crate_checked_test = platform_analysistest(_rust_crate_checked_test_impl, config_settings = {"//command_line_option:platforms": [str(HOST_PLATFORM)]})

def _library_link_test_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    found = False
    for linker_input in target[CcInfo].linking_context.linker_inputs.to_list():
        owner = str(linker_input.owner)
        if "gui_upstream" in owner:
            found = True
            for library in linker_input.libraries:
                asserts.equals(env, None, library.dynamic_library, "gui_upstream links as a dylib: " + owner)
        for flag in linker_input.user_link_flags:
            asserts.false(env, "dynamic_lookup" in flag, "dynamic_lookup flag on " + owner)
    asserts.true(env, found, "gui_upstream is not in the linking context")
    for action in analysistest.target_actions(env):
        asserts.false(env, action.mnemonic == "CppLink", "unexpected CppLink action")
    return analysistest.end(env)

_library_link_test = _host_test(_library_link_test_impl)

def _crt_static_test_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    asserts.equals(env, ctx.attr.crt_static, target[DxMsvcCrtInfo].crt_static, "Rustc +crt-static under " + str(target.label))
    return analysistest.end(env)

_crt_static_test = _host_test(
    _crt_static_test_impl,
    attrs = {"crt_static": attr.bool(doc = "Whether a Rustc action below the target keeps +crt-static.")},
    config_settings = {str(Label("@rules_rust//rust/settings:extra_rustc_flag")): ["-Ctarget-feature=+crt-static"]},
    extra_target_under_test_aspects = [dx_msvc_crt_aspect],
)

def _bridge_test_impl(ctx):
    env = analysistest.begin(ctx)
    actions = [action for action in analysistest.target_actions(env) if action.mnemonic == "QtRustBridge"]
    asserts.equals(env, 1, len(actions))
    argv = actions[0].argv
    asserts.true(env, argv[0].removesuffix(".exe").endswith("/qt_rust_bridge_subcommand"), "action runs " + argv[0])
    for want in ["qt_rust_bridge", "qt", "qt/tests/fixtures/qt_rust/model/ledger_model.rs", "qt/tests/fixtures/qt_rust/model/ledger_model"]:
        asserts.true(env, want in argv, "{} missing from {}".format(want, argv))
    outputs = [f.basename for f in actions[0].outputs.to_list()]
    asserts.equals(env, ["ledger_model.cxx.cpp", "ledger_model.cxx.h", "ledger_model.cxxqt.cpp", "ledger_model.cxxqt.h"], sorted(outputs))
    asserts.equals(env, sorted(outputs), sorted([arg.rpartition("/")[2] for arg in argv if arg.rpartition("/")[2] in outputs]))
    asserts.equals(env, "", actions[0].env.get("CLANG_FORMAT_BINARY"), "the bridge must not run a host clang-format")
    return analysistest.end(env)

_bridge_test = _host_test(_bridge_test_impl)

def _bridge_generator_test_impl(ctx):
    env = analysistest.begin(ctx)
    argv = _argv(env, "QtRustBridge")
    asserts.true(env, argv[0].endswith("/stub_generator.sh"), "action runs " + str(argv))
    asserts.true(env, "qt" in argv, str(argv))
    return analysistest.end(env)

_bridge_generator_test = analysistest.make(_bridge_generator_test_impl)

def _argv(env, mnemonic):
    actions = [action for action in analysistest.target_actions(env) if action.mnemonic == mnemonic]
    if len(actions) == 0:
        return []
    return actions[0].argv

def _compile_test_impl(ctx):
    env = analysistest.begin(ctx)
    argv = _argv(env, "CppCompile")
    asserts.true(env, "-DDX_QT_SELECTED=1" in argv, "selected copt missing: " + str(argv))
    asserts.true(env, "-Iqt/tests" in argv, "package include missing: " + str(argv))
    system = _system_includes(argv)
    asserts.true(env, len([d for d in system if d.endswith("/include/QtCore")]) > 0, "Qt headers are not system includes: " + str(argv))
    asserts.equals(env, [], [arg for arg in argv if arg.startswith(("-I", "/I")) and arg.endswith("/include/QtCore")])
    return analysistest.end(env)

_compile_test = _host_test(_compile_test_impl)

def _runtime_compile_test_impl(ctx):
    env = analysistest.begin(ctx)
    argv = _argv(env, "CppCompile")
    system = _system_includes(argv)
    asserts.true(env, len([d for d in system if d.endswith("/include/QtCore")]) > 0, "the CXX-Qt runtime compiles without the Qt headers: " + str(argv))
    return analysistest.end(env)

_runtime_compile_test = _host_test(_runtime_compile_test_impl)

def _moc_test_impl(ctx):
    env = analysistest.begin(ctx)
    argv = _argv(env, "QtMoc")
    asserts.true(env, "--output-json" in argv, str(argv))
    asserts.true(env, "-fqt/tests/fixtures/widgets/ticker.h" in argv, str(argv))
    asserts.true(env, len([arg for arg in argv if arg.startswith("-I") and arg.endswith("/include/QtCore")]) > 0, str(argv))
    asserts.true(env, len([arg for arg in argv if arg.endswith("qt/tests/fixtures/widgets/ticker.h")]) > 0, str(argv))
    outputs = [f.basename for action in analysistest.target_actions(env) if action.mnemonic == "QtMoc" for f in action.outputs.to_list()]
    asserts.equals(env, ["moc_fixtures_widgets_ticker.cpp", "moc_fixtures_widgets_ticker.cpp.json"], sorted(outputs))
    return analysistest.end(env)

_moc_test = _host_test(_moc_test_impl)

def _uic_test_impl(ctx):
    env = analysistest.begin(ctx)
    argv = _argv(env, "QtUic")
    asserts.true(env, len([arg for arg in argv if arg.endswith("qt/tests/fixtures/widgets/dialog.ui")]) > 0, str(argv))
    asserts.true(env, len([arg for arg in argv if arg.endswith("qt/tests/_qt/form/ui_dialog.h")]) > 0, str(argv))
    return analysistest.end(env)

_uic_test = _host_test(_uic_test_impl)

def _widgets_test_impl(ctx):
    env = analysistest.begin(ctx)
    headers = [f.short_path for f in analysistest.target_under_test(env)[CcInfo].compilation_context.headers.to_list()]
    for want in ["/include/QtWidgets/QDialog", "/include/QtGui/QFont", "qt/tests/_qt/form/ui_dialog.h"]:
        asserts.true(env, len([h for h in headers if h.endswith(want)]) > 0, "missing " + want)
    return analysistest.end(env)

_widgets_test = _host_test(_widgets_test_impl)

def _lrelease_test_impl(ctx):
    env = analysistest.begin(ctx)
    argv = _argv(env, "QtLrelease")
    asserts.true(env, "qt/tests/fixtures/widgets/de.ts" in argv, str(argv))
    asserts.true(env, len([arg for arg in argv if arg.endswith("qt/tests/_qt/translated/i18n/de.qm")]) > 0, str(argv))
    embedded = [f.basename for action in analysistest.target_actions(env) if action.mnemonic == "QtRcc" for f in action.inputs.to_list()]
    asserts.true(env, "de.qm" in embedded, str(embedded))
    return analysistest.end(env)

_lrelease_test = _host_test(_lrelease_test_impl)

def _runpath_test_impl(ctx):
    env = analysistest.begin(ctx)
    argv = _argv(env, "CppLink")
    asserts.equals(env, ctx.attr.bundled, ctx.attr.flag in argv, str(argv))
    return analysistest.end(env)

_runpath_test = _host_test(_runpath_test_impl, attrs = {
    "bundled": attr.bool(mandatory = True),
    "flag": attr.string(mandatory = True),
})

def _frameworks_test_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    flags = [flag for linker_input in target[CcInfo].linking_context.linker_inputs.to_list() for flag in linker_input.user_link_flags]
    files = [f.short_path for f in target[DefaultInfo].default_runfiles.files.to_list()]
    asserts.equals(env, ctx.attr.flags, flags)
    asserts.equals(env, ctx.attr.files, files)
    return analysistest.end(env)

_frameworks_test = _host_test(_frameworks_test_impl, attrs = {
    "files": attr.string_list(),
    "flags": attr.string_list(),
})

def _bundle_test_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    prefix = "qt/tests/fixtures/qt_tasks/app/" + target.label.name + "/"
    members = [f.short_path[len(prefix):] for f in target[DefaultInfo].files.to_list()]
    for want in ["lib/libQt6Core.so.6", "lib/libQt6Qml.so.6", "lib/libicuuc.so.73", "lib/libstdc++.so.6", "qml/QML/qmldir", "qml/QtQml/qmldir", "qml/QtQml/libqmlplugin.so", "licenses/qt/LGPL-3.0-only.txt"]:
        asserts.true(env, want in members, "missing " + want)
    asserts.false(env, "lib/libQt6Core.so" in members, "unversioned library staged")
    asserts.equals(env, [], [m for m in members if m.startswith("qml/QtQuick/")])
    for unwanted in ["Gui", "Quick", "Widgets", "XcbQpa", "WaylandClient", "EglFSDeviceIntegration"]:
        asserts.equals(env, [], [m for m in members if m.startswith("lib/libQt6" + unwanted)], unwanted + " is staged")
    for want in ["licenses/fmt/LICENSE", "licenses/llvm/LICENSE.TXT"]:
        asserts.true(env, want in members, "missing " + want)
    return analysistest.end(env)

_bundle_test = analysistest.make(_bundle_test_impl)

def _macos_bundle_test_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    prefix = "qt/tests/fixtures/qt_tasks/app/" + target.label.name + "/"
    members = [f.short_path[len(prefix):] for f in target[DefaultInfo].files.to_list()]
    for want in ["lib/QtCore.framework/Versions/A/QtCore", "lib/QtQml.framework/Versions/A/QtQml", "qml/QtQml/libqmlplugin.dylib"]:
        asserts.true(env, want in members, "missing " + want)
    asserts.equals(env, [], [m for m in members if "/Headers/" in m or "/Headers" == m[-8:]], "headers staged")
    for unwanted in ["Gui", "Quick", "Widgets"]:
        asserts.equals(env, [], [m for m in members if m.startswith("lib/Qt" + unwanted + ".framework")], unwanted + " is staged")
    return analysistest.end(env)

_macos_bundle_test = analysistest.make(_macos_bundle_test_impl)

def _tidy_profile_test_impl(ctx):
    env = analysistest.begin(ctx)
    info = analysistest.target_under_test(env)[ClangSyntaxInfo]
    want = ctx.attr.profile[DxClangTidyProfileInfo] if ctx.attr.profile else None
    if want:
        asserts.true(env, info.tidy_config.endswith("/bin/" + want.config.short_path), info.tidy_config)
        asserts.equals(env, want.disabled_checks, info.tidy_disabled_checks)
    else:
        asserts.true(env, info.tidy_config != "", "want the shipped config")
        asserts.false(env, info.tidy_config.endswith("tidy_config.clang-tidy"), info.tidy_config)
        asserts.equals(env, [], info.tidy_disabled_checks)
    return analysistest.end(env)

_tidy_profile_test = _host_test(
    _tidy_profile_test_impl,
    attrs = {"profile": attr.label(providers = [DxClangTidyProfileInfo])},
    extra_target_under_test_aspects = [clang_syntax_aspect],
)

def _user_tidy_config_test_impl(ctx):
    env = analysistest.begin(ctx)
    info = analysistest.target_under_test(env)[ClangSyntaxInfo]
    asserts.true(env, info.tidy_config.endswith("/own.clang-tidy"), info.tidy_config)
    asserts.equals(env, [], info.tidy_disabled_checks)
    return analysistest.end(env)

_user_tidy_config_test = _host_test(
    _user_tidy_config_test_impl,
    config_settings = {str(Label("//config:config_clang_tidy")): str(Label("//cc/tests/fixtures/clang_tidy:own_config"))},
    extra_target_under_test_aspects = [clang_syntax_aspect],
)

def qt_rules_tests(name):
    """Declares the Qt rules unit and analysis tests."""
    starlark_test(
        name = name + "_unit",
        mode = "unit",
        checks = _unit_checks(),
    )
    _tidy_profile_test(
        name = name + "_tidy_profile_qt",
        size = "small",
        profile = "//qt/private:clang_tidy_profile",
        target_under_test = ":selected",
        target_compatible_with = _HOST_COMPATIBLE_WITH,
    )
    _tidy_profile_test(
        name = name + "_tidy_profile_qt_test",
        size = "small",
        profile = "//qt/private:clang_tidy_profile_test",
        target_under_test = ":gui",
        target_compatible_with = _HOST_COMPATIBLE_WITH,
    )
    _tidy_profile_test(
        name = name + "_tidy_profile_plain",
        size = "small",
        target_under_test = ":plain",
    )
    _user_tidy_config_test(
        name = name + "_tidy_profile_user_config",
        size = "small",
        target_under_test = ":gui",
        target_compatible_with = _HOST_COMPATIBLE_WITH,
    )
    _module_test(
        name = name + "_module",
        size = "small",
        target_under_test = "//qt/tests/fixtures/qt_app/tally",
        target_compatible_with = _HOST_COMPATIBLE_WITH,
    )
    for target, owned in {"included": ["selected.cc", "ticker.h"], "included_app": ["app.cc", "ticker.h"]}.items():
        _owned_test(
            name = name + "_owned_" + target,
            size = "small",
            owned = owned,
            target_under_test = ":" + target,
            target_compatible_with = _HOST_COMPATIBLE_WITH,
        )
    _platforms_test(
        name = name + "_platforms",
        size = "small",
        target_under_test = ":plain",
    )
    _runtime_compile_test(
        name = name + "_runtime_compile",
        size = "small",
        target_under_test = "@dx_qt//:cxx_qt",
        target_compatible_with = _HOST_COMPATIBLE_WITH,
    )
    _runtime_compile_test(
        name = name + "_probe_compile",
        size = "small",
        target_under_test = ":probe_upstream",
        target_compatible_with = _HOST_COMPATIBLE_WITH,
    )
    _compile_test(
        name = name + "_compile",
        size = "small",
        target_under_test = ":selected_upstream",
        target_compatible_with = _HOST_COMPATIBLE_WITH,
    )
    _moc_test(
        name = name + "_moc",
        size = "small",
        target_under_test = ":selected_qt",
        target_compatible_with = _HOST_COMPATIBLE_WITH,
    )
    _uic_test(
        name = name + "_uic",
        size = "small",
        target_under_test = ":form_qt",
        target_compatible_with = _HOST_COMPATIBLE_WITH,
    )
    _widgets_test(
        name = name + "_widgets",
        size = "small",
        target_under_test = ":form",
        target_compatible_with = _HOST_COMPATIBLE_WITH,
    )
    _lrelease_test(
        name = name + "_lrelease",
        size = "small",
        target_under_test = ":translated_qt",
        target_compatible_with = _HOST_COMPATIBLE_WITH,
    )
    _runpath_test(
        name = name + "_runpath",
        bundled = True,
        flag = "-Wl,--disable-new-dtags,-rpath,$ORIGIN/resources/lib",
        target_under_test = ":plain_app_upstream",
        target_compatible_with = _LINUX,
    )
    _runpath_test(
        name = name + "_macos_runpath",
        size = "small",
        bundled = True,
        flag = QT_BUNDLE_MACOS_RUNPATH,
        target_under_test = ":plain_app_upstream",
        target_compatible_with = _MACOS_ARM64,
    )
    _runpath_test(
        name = name + "_test_runpath",
        bundled = False,
        flag = "-Wl,--disable-new-dtags,-rpath,$ORIGIN/resources/lib",
        target_under_test = ":plain_test_upstream",
        target_compatible_with = _LINUX,
    )
    _runpath_test(
        name = name + "_macos_test_runpath",
        size = "small",
        bundled = False,
        flag = QT_BUNDLE_MACOS_RUNPATH,
        target_under_test = ":plain_test_upstream",
        target_compatible_with = _MACOS_ARM64,
    )
    _library_link_test(
        name = name + "_library_link",
        size = "small",
        target_under_test = ":gui_upstream",
    )
    _frameworks_test(
        name = name + "_frameworks",
        size = "small",
        files = ["qt/tests/frameworks_fixture/QtFake.framework/Versions/A/QtFake"],
        flags = ["-Wl,-rpath,@loader_path/frameworks_fixture"],
        target_under_test = ":frameworks_fixture",
    )
    _frameworks_test(
        name = name + "_linux_frameworks",
        target_under_test = ":plain_app_qt_frameworks",
        target_compatible_with = _LINUX_X86_64,
    )
    _frameworks_test(
        name = name + "_macos_frameworks",
        size = "small",
        files = ["qt/tests/plain_app_qt_frameworks/QtCore.framework/Versions/A/" + path for path in ["QtCore", "Resources/Info.plist", "Resources/PrivacyInfo.xcprivacy", "Resources/QtCore.prl", "_CodeSignature/CodeResources"]],
        flags = ["-Wl,-rpath,@loader_path/plain_app_qt_frameworks"],
        target_under_test = ":plain_app_qt_frameworks",
        target_compatible_with = _MACOS_ARM64,
    )
    _bundle_test(
        name = name + "_bundle",
        size = "small",
        target_under_test = "//qt/tests/fixtures/qt_tasks/app:runtime",
        target_compatible_with = _LINUX,
    )
    _macos_bundle_test(
        name = name + "_macos_bundle",
        size = "small",
        target_under_test = "//qt/tests/fixtures/qt_tasks/app:runtime",
        target_compatible_with = _MACOS_ARM64,
    )
    _rust_crate_checked_test(
        name = name + "_rust_crate_checked",
        size = "small",
        target_under_test = "//qt/tests/fixtures/qt_rust/model:model_rust_lint_results",
        target_compatible_with = _HOST_COMPATIBLE_WITH,
    )
    _rust_module_test(
        name = name + "_rust_module",
        size = "small",
        target_under_test = "//qt/tests/fixtures/qt_rust/model",
        target_compatible_with = _HOST_COMPATIBLE_WITH,
    )
    _crt_static_test(
        name = name + "_rust_dynamic_crt",
        size = "small",
        crt_static = False,
        target_under_test = "//qt/tests/fixtures/qt_rust/model:model_crate",
        target_compatible_with = _WINDOWS,
    )
    _crt_static_test(
        name = name + "_rust_static_crt",
        size = "small",
        crt_static = True,
        target_under_test = "//qt/tests/fixtures/qt_rust/model:model_rust",
        target_compatible_with = _WINDOWS,
    )
    _bridge_test(
        name = name + "_bridge",
        size = "small",
        target_under_test = "//qt/tests/fixtures/qt_rust/model:model_bridge",
        target_compatible_with = _HOST_COMPATIBLE_WITH,
    )
    _bridge_generator_test(
        name = name + "_bridge_generator",
        size = "small",
        target_under_test = "//qt/tests/fixtures/other:custom_generator_bridge",
    )
    twins = ["first/twin.cc", "second/twin.cc"]
    for twin in twins:
        write_file(name = name + "_" + twin.partition("/")[0] + "_twin", out = twin, content = [], tags = ["manual"])
    qt_cc_library(name = "twin_moc_sources", srcs = twins, moc_srcs = twins, tags = ["manual"])
    qt_cc_library(name = "unlisted_moc_source", moc_srcs = twins[:1], tags = ["manual"])
    failures = {
        "bad_depends": "qml_depends uri 'QtQml.2Models' segment '2Models' must start with a letter",
        "bad_uri": "uri '1Bad' segment '1Bad' must start with a letter",
        "bundle_bad_license": "//qt/tests:bundle_bad_license: license 'qt/tests/probe.cc' is not below a licenses directory",
        "bundle_unknown_module": "//qt/tests:bundle_unknown_module: QML module 'Tasks.Missing' is not in the import tree",
        "clashing_translations": "translated_other both embed :/i18n/de.qm",
        "twin_translations": "both produce de.qm",
        "twin_moc_sources": "rules_test_second_twin' both produce twin.moc; give each its own target",
        "unlisted_moc_source": "rules_test_first_twin' must also be in srcs",
        "foreign": "shared.h' must be in package qt/tests; give it its own target",
        "rust_foreign": "bridge '" + str(Label("//qt/tests/fixtures/other:bridge.rs")) + "' must be in package qt/tests; give it its own target",
    }
    for fixture in sorted(failures.keys()):
        _failure_test(
            name = name + "_" + fixture,
            size = "small",
            target_under_test = ":" + fixture,
            expected_failure_substring = failures[fixture],
            target_compatible_with = _HOST_COMPATIBLE_WITH,
        )
    native.test_suite(
        name = name,
        tests = [":" + name + "_" + suffix for suffix in ["unit", "tidy_profile_qt", "tidy_profile_qt_test", "tidy_profile_plain", "tidy_profile_user_config", "platforms", "module", "rust_module", "rust_dynamic_crt", "rust_static_crt", "bridge", "bridge_generator", "compile", "moc", "uic", "widgets", "lrelease", "runpath", "test_runpath", "frameworks", "linux_frameworks", "bundle", "macos_runpath", "macos_test_runpath", "macos_bundle", "library_link"] + sorted(failures.keys())],
    )
