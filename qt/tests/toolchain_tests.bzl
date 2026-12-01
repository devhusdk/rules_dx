"""Qt SDK pin, request and generated BUILD coverage."""

load("//core:host.bzl", "host_cell_of")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load("//core/private/testing:defs.bzl", "expect_contains", "expect_equal", "expect_false", "expect_true", "starlark_test")
load("//qt/private/platforms:libc.bzl", "glibc_at_least")
load("//qt/private/toolchain:layout_linux.bzl", LINUX_LAYOUT = "LAYOUT")
load("//qt/private/toolchain:layout_macos.bzl", MACOS_LAYOUT = "LAYOUT")
load("//qt/private/toolchain:layout_windows.bzl", WINDOWS_LAYOUT = "LAYOUT")
load(
    "//qt/private/toolchain:pins.bzl",
    "CELLS",
    "IDENTITIES",
    "LAYOUTS",
    "MODULES",
    "QT_LIBRARY_LICENSE",
    "QT_TOOL_LICENSE",
    "QT_VERSION",
    "RUNTIME_MIRROR",
    "RUNTIME_REPOSITORIES",
)
load(
    "//qt/private/toolchain:repos.bzl",
    "HUB_NAME",
    "canonical_id_for",
    "cell_build",
    "cell_errors",
    "cell_from_json",
    "cell_repository_name",
    "cell_spec",
    "closure_libraries",
    "consumer_cells",
    "default_request",
    "effective_cells",
    "hub_build",
    "hub_targets",
    "module_repository_name",
    "no_match_error",
    "pin_errors",
    "qualified_cells",
    "request_errors",
    "runtime_url_for",
    "stub_build",
    "target_module",
    "unsupported_hosts",
    "url_for",
)
load("//qt/private/toolchain:tool.bzl", "qt_tool_descriptor")

def _request(**kwargs):
    base = default_request()
    return struct(**{key: kwargs.get(key, getattr(base, key)) for key in [
        "mirror",
        "runtime_mirror",
        "version",
    ]})

def _package(cell, name):
    for package in CELLS[cell].runtime.packages:
        if package.name == name:
            return package
    fail("no runtime package " + name)

def _closure_packages(cell, closure):
    return [package.name for package in CELLS[cell].runtime.packages if package.closure == closure]

def _pin_checks():
    return [
        expect_equal("x86_64 runtime", [CELLS["linux_x86_64"].runtime.arch, CELLS["linux_x86_64"].runtime.release], ["x86_64", "9.6"]),
        expect_equal("x86_64 glibc floor", CELLS["linux_x86_64"].runtime.glibc, "2.34"),
        expect_equal("x86_64 libstdc++ version", CELLS["linux_x86_64"].runtime.libstdcxx, "11.5.0"),
        expect_equal("x86_64 font", CELLS["linux_x86_64"].runtime.font.file, "dejavu-sans-fonts-2.37-18.el9.noarch.rpm"),
        expect_equal("arm64 runtime", [CELLS["linux_arm64"].runtime.arch, CELLS["linux_arm64"].runtime.release], ["aarch64", "10.1"]),
        expect_equal("arm64 glibc floor", CELLS["linux_arm64"].runtime.glibc, "2.39"),
        expect_equal("arm64 libstdc++ version", CELLS["linux_arm64"].runtime.libstdcxx, "14.3.0"),
        expect_equal("arm64 font", CELLS["linux_arm64"].runtime.font.file, "dejavu-sans-fonts-2.37-25.el10.noarch.rpm"),
        expect_equal("arm64 core runtime packages", _closure_packages("linux_arm64", "core"), [
            "glib2",
            "libbrotli",
            "libgcc",
            "libstdc++",
            "libzstd",
            "pcre2",
            "zlib-ng-compat",
        ]),
        expect_equal("arm64 display runtime packages", _closure_packages("linux_arm64", "display"), [
            "libICE",
            "libSM",
            "libX11-xcb",
            "libffi",
            "libuuid",
            "libwayland-client",
            "libwayland-cursor",
            "libwayland-egl",
            "libxkbcommon-x11",
            "xcb-util",
            "xcb-util-cursor",
            "xcb-util-image",
            "xcb-util-keysyms",
            "xcb-util-renderutil",
            "xcb-util-wm",
        ]),
        expect_false("arm64 gui closure skips krb5", "krb5-libs" in _closure_packages("linux_arm64", "gui")),
        expect_equal("blocked cells carry no runtime", [cell for cell in CELLS if CELLS[cell].blocker != "" and CELLS[cell].runtime != None], []),
        expect_equal("qualified cells have an identity", [cell for cell in qualified_cells() if IDENTITIES[cell] == None], []),
        expect_equal("blocked cells have no identity", [cell for cell in CELLS if CELLS[cell].blocker != "" and IDENTITIES[cell] != None], []),
        expect_equal(
            "linux identities follow the runtime",
            [cell for cell in qualified_cells() if CELLS[cell].layout.os == "linux" and IDENTITIES[cell] != struct(arch = CELLS[cell].runtime.arch, os = "linux", min_runtime = "glibc-" + CELLS[cell].runtime.glibc)],
            [],
        ),
        expect_equal(
            "linux glibc floors are llvm libc constraints",
            [cell for cell in qualified_cells() if CELLS[cell].layout.os == "linux" and glibc_at_least(CELLS[cell].runtime.glibc)[:1] != [CELLS[cell].runtime.glibc]],
            [],
        ),
        expect_equal("macos cells pin no runtime", [cell for cell in qualified_cells() if CELLS[cell].layout.os == "macos" and CELLS[cell].runtime != None], []),
        expect_equal(
            "macos needs cover every layout plugin and display plugin",
            [
                plugin
                for cell in qualified_cells()
                if CELLS[cell].layout.os == "macos"
                for plugin in [p for group in CELLS[cell].layout.runtime_plugins.values() for p in group] + [p for group in CELLS[cell].layout.display_plugins.values() for p in group] + ["plugins/platforms/" + n for n in CELLS[cell].layout.platform_plugins]
                if plugin.removeprefix("plugins/") not in CELLS[cell].needs.runtime_plugin
            ],
            [],
        ),
        expect_equal("windows cells pin no runtime", [cell for cell in qualified_cells() if CELLS[cell].layout.os == "windows" and CELLS[cell].runtime != None], []),
        expect_equal(
            "windows needs cover every layout plugin",
            [
                plugin
                for cell in qualified_cells()
                if CELLS[cell].layout.os == "windows" and CELLS[cell].needs != None
                for plugin in [p for group in CELLS[cell].layout.runtime_plugins.values() for p in group] + ["plugins/platforms/" + n for n in CELLS[cell].layout.platform_plugins]
                if plugin.removeprefix("plugins/") not in CELLS[cell].needs.runtime_plugin
            ],
            [],
        ),
        expect_equal("windows cells build with msvc", [cell for cell in qualified_cells() if CELLS[cell].layout.os == "windows" and (CELLS[cell].layout.compiler != "msvc" or "@llvm//constraints/windows/abi:msvc" not in CELLS[cell].constraints)], []),
        expect_equal("other layouts declare no compiler", [LINUX_LAYOUT.compiler, MACOS_LAYOUT.compiler], ["", ""]),
        expect_equal("linux cells share the linux layout", [cell for cell in qualified_cells() if CELLS[cell].layout.os == "linux" and CELLS[cell].layout != LINUX_LAYOUT], []),
        expect_equal("windows layout names import libraries", [WINDOWS_LAYOUT.library("Core"), WINDOWS_LAYOUT.shared("Core")], ["Qt6Core.lib", "bin/Qt6Core.dll"]),
        expect_equal("windows layout runs tools from bin", [WINDOWS_LAYOUT.tool("libexec/moc"), WINDOWS_LAYOUT.tool("bin/lrelease")], ["bin/moc.exe", "bin/lrelease.exe"]),
        expect_equal("linux layout names libraries by soname", LINUX_LAYOUT.library("Core"), "libQt6Core.so.6"),
        expect_equal("macos layout names libraries by framework binary", MACOS_LAYOUT.library("Core"), "QtCore.framework/Versions/A/QtCore"),
        expect_equal("layouts name their link kind", [LINUX_LAYOUT.link, MACOS_LAYOUT.link], ["srcs", "framework"]),
        expect_equal("runtime mirror is the vault root", RUNTIME_MIRROR, "https://vault.almalinux.org"),
        expect_equal("library license", QT_LIBRARY_LICENSE, "LicenseRef-Qt-Commercial OR LGPL-3.0-only OR GPL-2.0-only OR GPL-3.0-only"),
        expect_equal("tool license", QT_TOOL_LICENSE, "LicenseRef-Qt-Commercial OR GPL-3.0-only WITH Qt-GPL-exception-1.0"),
        expect_equal("pin errors", pin_errors(), []),
        expect_equal("qualified cells", qualified_cells(), ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"]),
        expect_equal("cells", sorted(CELLS.keys()), ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"]),
        expect_equal("blocked cells pass the pin checks", [cell for cell in CELLS if CELLS[cell].blocker != "" and cell_errors(cell, CELLS[cell]) != []], []),
        expect_equal("modules", sorted(MODULES.keys()), ["qtbase", "qtdeclarative", "qttools"]),
        expect_equal("qttools keeps lrelease only", MODULES["qttools"].files, ["bin/lrelease", "modules/Linguist.json", "sbom/qttools-" + QT_VERSION + ".spdx.json"]),
        expect_equal("platform plugins", LINUX_LAYOUT.platform_plugins, ["libqminimal.so", "libqoffscreen.so"]),
        expect_equal("display plugins", LINUX_LAYOUT.display_plugins, {
            "wayland": [
                "plugins/platforms/libqwayland.so",
                "plugins/wayland-decoration-client/libbradient.so",
                "plugins/wayland-graphics-integration-client/libqt-plugin-wayland-egl.so",
                "plugins/wayland-shell-integration/libxdg-shell.so",
            ],
            "xcb": [
                "plugins/platforms/libqxcb.so",
                "plugins/xcbglintegrations/libqxcb-egl-integration.so",
                "plugins/xcbglintegrations/libqxcb-glx-integration.so",
            ],
        }),
        expect_equal("runtime plugins", LINUX_LAYOUT.runtime_plugins, {
            "imageformats": [
                "plugins/imageformats/libqgif.so",
                "plugins/imageformats/libqico.so",
                "plugins/imageformats/libqjpeg.so",
            ],
            "platformthemes": ["plugins/platformthemes/libqxdgdesktopportal.so"],
            "tls": [
                "plugins/tls/libqcertonlybackend.so",
                "plugins/tls/libqopensslbackend.so",
            ],
        }),
        expect_equal("display runtime packages", _closure_packages("linux_x86_64", "display"), [
            "libX11-xcb",
            "libffi",
            "libwayland-client",
            "libwayland-cursor",
            "libwayland-egl",
            "libxkbcommon-x11",
            "xcb-util",
            "xcb-util-cursor",
            "xcb-util-image",
            "xcb-util-keysyms",
            "xcb-util-renderutil",
            "xcb-util-wm",
        ]),
        expect_equal("display closure sonames", closure_libraries("linux_x86_64", "display"), [
            "libX11-xcb.so.1",
            "libffi.so.8",
            "libwayland-client.so.0",
            "libwayland-cursor.so.0",
            "libwayland-egl.so.1",
            "libxcb-cursor.so.0",
            "libxcb-glx.so.0",
            "libxcb-icccm.so.4",
            "libxcb-image.so.0",
            "libxcb-keysyms.so.1",
            "libxcb-randr.so.0",
            "libxcb-render-util.so.0",
            "libxcb-render.so.0",
            "libxcb-shape.so.0",
            "libxcb-shm.so.0",
            "libxcb-sync.so.1",
            "libxcb-util.so.1",
            "libxcb-xfixes.so.0",
            "libxcb-xkb.so.1",
            "libxkbcommon-x11.so.0",
        ]),
        expect_equal("runtime repositories", RUNTIME_REPOSITORIES, ["AppStream", "BaseOS"]),
        expect_equal("icu libraries", LINUX_LAYOUT.icu_libraries, ["libicudata.so.73", "libicui18n.so.73", "libicuuc.so.73"]),
        expect_equal("core runtime packages", _closure_packages("linux_x86_64", "core"), [
            "glib2",
            "keyutils-libs",
            "krb5-libs",
            "libbrotli",
            "libcom_err",
            "libgcc",
            "libselinux",
            "libstdc++",
            "libzstd",
            "openssl-libs",
            "pcre",
            "pcre2",
            "zlib",
        ]),
        expect_equal("gui runtime packages", _closure_packages("linux_x86_64", "gui"), [
            "bzip2-libs",
            "dbus-libs",
            "fontconfig",
            "freetype",
            "graphite2",
            "harfbuzz",
            "libX11",
            "libXau",
            "libXext",
            "libcap",
            "libgcrypt",
            "libglvnd",
            "libglvnd-egl",
            "libglvnd-glx",
            "libgpg-error",
            "libpng",
            "libxcb",
            "libxkbcommon",
            "libxml2",
            "lz4-libs",
            "systemd-libs",
            "xz-libs",
        ]),
        expect_equal("gui closure sonames", closure_libraries("linux_x86_64", "gui"), [
            "libEGL.so.1",
            "libGL.so.1",
            "libGLX.so.0",
            "libGLdispatch.so.0",
            "libX11.so.6",
            "libXau.so.6",
            "libXext.so.6",
            "libbz2.so.1",
            "libcap.so.2",
            "libdbus-1.so.3",
            "libfontconfig.so.1",
            "libfreetype.so.6",
            "libgcrypt.so.20",
            "libgpg-error.so.0",
            "libgraphite2.so.3",
            "libharfbuzz.so.0",
            "liblz4.so.1",
            "liblzma.so.5",
            "libpng16.so.16",
            "libsystemd.so.0",
            "libxcb.so.1",
            "libxkbcommon.so.0",
            "libxml2.so.2",
        ]),
        expect_equal("core closure sonames", closure_libraries("linux_x86_64", "core"), [
            "libbrotlicommon.so.1",
            "libbrotlidec.so.1",
            "libcom_err.so.2",
            "libcrypto.so.3",
            "libgcc_s.so.1",
            "libglib-2.0.so.0",
            "libgssapi_krb5.so.2",
            "libgthread-2.0.so.0",
            "libicudata.so.73",
            "libicui18n.so.73",
            "libicuuc.so.73",
            "libk5crypto.so.3",
            "libkeyutils.so.1",
            "libkrb5.so.3",
            "libkrb5support.so.0",
            "libpcre.so.1",
            "libpcre2-8.so.0",
            "libselinux.so.1",
            "libstdc++.so.6",
            "libz.so.1",
            "libzstd.so.1",
        ]),
    ]

def _layout(**kwargs):
    fields = {
        "display_plugins": {},
        "icu_libraries": [],
        "tool": LINUX_LAYOUT.tool,
        "library": LINUX_LAYOUT.library,
        "link": "srcs",
        "os": "macos",
        "platform_plugins": [],
        "plugin_glob": "",
        "runtime_glob": "",
        "runtime_plugins": {},
    }
    fields.update(kwargs)
    return struct(**fields)

def _cell(layout, runtime = None):
    archive = struct(archive = "6.12.0-0-1qt.7z", sha256 = "0" * 64)
    return struct(
        archives = {key: archive for key in MODULES},
        blocker = "",
        constraints = ["@platforms//os:macos", "@platforms//cpu:arm64"],
        directory = "mac_x64/desktop",
        layout = layout,
        needs = None,
        release = "6.12.0-0-1",
        runtime = runtime,
    )

def _seam_checks():
    return [
        expect_equal(
            "qt_tool descriptor scrubs host Qt paths",
            qt_tool_descriptor("dx_qt_x/bin/moc.exe"),
            "program=dx_qt_x/bin/moc.exe\nunset=DYLD_FALLBACK_FRAMEWORK_PATH\nunset=DYLD_FALLBACK_LIBRARY_PATH\nunset=DYLD_FRAMEWORK_PATH\nunset=DYLD_INSERT_LIBRARIES\nunset=DYLD_LIBRARY_PATH\nunset=QML2_IMPORT_PATH\nunset=QML_IMPORT_PATH\nunset=QT_CONF_PATH\nunset=QT_PLUGIN_PATH\nunset=QT_QPA_PLATFORM_PLUGIN_PATH\n",
        ),
        expect_true(
            "qt_tool descriptor puts the library directory on LD_LIBRARY_PATH",
            qt_tool_descriptor("dx_qt_x/libexec/moc", "dx_qt_x/lib/libQt6Core.so.6").startswith("program=dx_qt_x/libexec/moc\nenv_dir=LD_LIBRARY_PATH\tdx_qt_x/lib/libQt6Core.so.6\nunset=DYLD_FALLBACK_FRAMEWORK_PATH\n"),
        ),
        expect_equal("linux host", [host_cell_of("linux", "amd64"), host_cell_of("linux", "aarch64")], ["linux_x86_64", "linux_arm64"]),
        expect_equal("macos host", [host_cell_of("Mac OS X", "x86_64"), host_cell_of("mac os x", "aarch64")], ["macos_x86_64", "macos_arm64"]),
        expect_equal("windows host", [host_cell_of("windows 11", "amd64"), host_cell_of("Windows 11", "aarch64")], ["windows_x86_64", "windows_arm64"]),
        expect_equal("windows server host", [host_cell_of("windows server 2022", "amd64"), host_cell_of("windows server 2022", "arm64")], ["windows_x86_64", "windows_arm64"]),
        expect_equal("non-linux cell needs no runtime closure or icu", cell_errors("macos_arm64", _cell(_layout())), []),
        expect_equal("linux cell needs a runtime closure and icu", cell_errors("linux_x", _cell(_layout(os = "linux", icu_libraries = ["libicuuc.so.73"]))), [
            "cell 'linux_x' pins no runtime closure",
            "cell 'linux_x' pins no 'icu' archive",
        ]),
        expect_equal("qualified cell needs a layout", cell_errors("bare", _cell(None)), ["cell 'bare' names no layout"]),
    ]

def _url_checks():
    return [
        expect_equal(
            "qtbase url",
            url_for("linux_x86_64", "qtbase"),
            "https://download.qt.io/online/qtsdkrepository/linux_x64/desktop/qt6_6120/qt6_6120/qt.qt6.6120.linux_gcc_64/" +
            "6.12.0-0-202609280346qtbase-Linux-RHEL_9_6-GCC-Linux-RHEL_9_6-X86_64.7z",
        ),
        expect_equal(
            "mirrored icu url",
            url_for("linux_x86_64", "icu", "https://mirror.example.com/qt"),
            "https://mirror.example.com/qt/linux_x64/desktop/qt6_6120/qt6_6120/qt.qt6.6120.linux_gcc_64/" +
            "6.12.0-0-202609280346icu-linux-Rhel8.6-x86_64.7z",
        ),
        expect_equal(
            "runtime url escapes plus",
            runtime_url_for("linux_x86_64", _package("linux_x86_64", "libstdc++")),
            "https://vault.almalinux.org/9.6/BaseOS/x86_64/os/Packages/libstdc%2B%2B-11.5.0-5.el9_5.alma.1.x86_64.rpm",
        ),
        expect_equal(
            "mirrored runtime url",
            runtime_url_for("linux_x86_64", _package("linux_x86_64", "zlib"), "https://mirror.example.com/alma"),
            "https://mirror.example.com/alma/9.6/BaseOS/x86_64/os/Packages/zlib-1.2.11-40.el9.x86_64.rpm",
        ),
        expect_equal(
            "AppStream runtime url",
            runtime_url_for("linux_x86_64", _package("linux_x86_64", "libX11")),
            "https://vault.almalinux.org/9.6/AppStream/x86_64/os/Packages/libX11-1.7.0-11.el9.x86_64.rpm",
        ),
        expect_equal(
            "arm64 qtbase url",
            url_for("linux_arm64", "qtbase"),
            "https://download.qt.io/online/qtsdkrepository/linux_arm64/desktop/qt6_6120/qt6_6120/qt.qt6.6120.linux_gcc_arm64/" +
            "6.12.0-0-202609280346qtbase-Linux-Ubuntu_24_04-GCC-Linux-Ubuntu_24_04-AARCH64.7z",
        ),
        expect_equal(
            "arm64 runtime url",
            runtime_url_for("linux_arm64", _package("linux_arm64", "libstdc++")),
            "https://vault.almalinux.org/10.1/BaseOS/aarch64/os/Packages/libstdc%2B%2B-14.3.1-2.1.el10.alma.1.aarch64.rpm",
        ),
        expect_equal(
            "macos qtbase url",
            url_for("macos_arm64", "qtbase"),
            "https://download.qt.io/online/qtsdkrepository/mac_x64/desktop/qt6_6120/qt6_6120/qt.qt6.6120.clang_64/" +
            "6.12.0-0-202609280346qtbase-MacOS-MacOS_26-Clang-MacOS-MacOS_26-X86_64-ARM64.7z",
        ),
        expect_equal("cache identity", canonical_id_for("https://x/y.7z"), "dx-qt-archive:https://x/y.7z"),
    ]

def _request_checks():
    return [
        expect_equal("default request is clean", request_errors(default_request()), []),
        expect_equal("other version fails", request_errors(_request(version = "6.8.3")), [
            "qt: version '6.8.3' is not pinned; want 6.12.0",
        ]),
        expect_equal("plain http mirrors fail", request_errors(_request(mirror = "http://a", runtime_mirror = "http://b")), [
            "qt: mirror 'http://a' must use https",
            "qt: runtime_mirror 'http://b' must use https",
        ]),
        expect_equal("https mirrors pass", request_errors(_request(mirror = "https://a", runtime_mirror = "https://b")), []),
    ]

def _build_checks():
    hub = hub_build({cell: cell_repository_name(cell) for cell in qualified_cells()}, "//qt/private:defs.bzl")
    arm64 = cell_build("linux_arm64", "qtbase", "@rules_cc//cc:defs.bzl", "//qt/private/toolchain:unsupported.bzl", "//qt/private/toolchain:needs.bzl", "//qt/private/toolchain:tool.bzl")
    base = cell_build("linux_x86_64", "qtbase", "@rules_cc//cc:defs.bzl", "//qt/private/toolchain:unsupported.bzl", "//qt/private/toolchain:needs.bzl", "//qt/private/toolchain:tool.bzl")
    full = cell_build("linux_x86_64", "qtdeclarative", "@rules_cc//cc:defs.bzl", "//qt/private/toolchain:unsupported.bzl", "//qt/private/toolchain:needs.bzl", "//qt/private/toolchain:tool.bzl")
    tools = cell_build("linux_x86_64", "qttools", "@rules_cc//cc:defs.bzl", "//qt/private/toolchain:unsupported.bzl", "//qt/private/toolchain:needs.bzl", "//qt/private/toolchain:tool.bzl")
    macos = cell_build("macos_arm64", "qtbase", "@rules_cc//cc:defs.bzl", "//qt/private/toolchain:unsupported.bzl", "//qt/private/toolchain:needs.bzl", "//qt/private/toolchain:tool.bzl")
    macos_full = cell_build("macos_arm64", "qtdeclarative", "@rules_cc//cc:defs.bzl", "//qt/private/toolchain:unsupported.bzl", "//qt/private/toolchain:needs.bzl", "//qt/private/toolchain:tool.bzl")
    blocked_cells = dict(CELLS, windows_arm64 = struct(**dict({field: getattr(CELLS["windows_arm64"], field) for field in dir(CELLS["windows_arm64"])}, blocker = "pending (#6544)")))
    windows = cell_build("windows_x86_64", "qtbase", "@rules_cc//cc:defs.bzl", "//qt/private/toolchain:unsupported.bzl", "//qt/private/toolchain:needs.bzl", "//qt/private/toolchain:tool.bzl")
    return [
        expect_equal("the hub routes every rules_dx host to a cell or the unsupported target", [host for host in HOST_PLATFORMS if '        ":%s": ' % host not in hub], []),
        expect_contains("an unqualified rules_dx host selects the unsupported target", hub, '        ":macos_x86_64": ":dx_unsupported",'),
        expect_contains("the hub declares the unsupported target", hub, 'filegroup(\n    name = "dx_unsupported",\n    target_compatible_with = ["@platforms//:incompatible"],\n)'),
        expect_equal("a consumer cell serving a host keeps it out of the unsupported set", unsupported_hosts({"intel": ["@platforms//os:macos", "@platforms//cpu:x86_64"]}), [host for host in HOST_PLATFORMS if host != "macos_x86_64"]),
        expect_equal("every qualified cell defines every hub target", [
            cell + ":" + target
            for cell in qualified_cells()
            for target in hub_targets()
            if ('    name = "%s",' % target) not in cell_build(cell, target_module(target), "@rules_cc//cc:defs.bzl", "//qt/private/toolchain:unsupported.bzl", "//qt/private/toolchain:needs.bzl", "//qt/private/toolchain:tool.bzl")
        ], []),
        expect_equal("a stub cell defines every hub target", [
            target
            for target in hub_targets()
            if ('    name = "%s",' % target) not in stub_build(target_module(target), "//qt/private/toolchain:unsupported.bzl", "no rpm")
        ], []),
        expect_contains("a stub cell refuses its libraries", stub_build("qtbase", "//qt/private/toolchain:unsupported.bzl", "no rpm"), 'qt_unsupported(\n    name = "core",\n    reason = "no rpm",'),
        expect_contains("a stub cell ships no runtime", stub_build("qtbase", "//qt/private/toolchain:unsupported.bzl", "no rpm"), 'filegroup(\n    name = "runtime",\n    srcs = [],'),
        expect_contains("macos core links the framework binary", macos, '    additional_linker_inputs = ["lib/QtCore.framework/Versions/A/QtCore"],\n    linkopts = ["$(execpath lib/QtCore.framework/Versions/A/QtCore)"],'),
        expect_false("macos cell links no srcs", 'srcs = ["lib/' in macos),
        expect_false("macos cell has no closure", 'name = "closure"' in macos or ":gui_closure" in macos),
        expect_contains("macos cell ships no fonts", macos, 'name = "fonts",\n    srcs = [],'),
        expect_contains("macos cell refuses xcb", macos, 'qt_unsupported(\n    name = "display_xcb",\n    reason = "not available on the macos_arm64 Qt cell",'),
        expect_contains("macos cell ships cocoa", macos, 'name = "display_cocoa",\n    srcs = ["plugins/platforms/libqcocoa.dylib"],'),
        expect_contains("macos cell refuses platformthemes", macos, 'qt_unsupported(\n    name = "plugins_platformthemes",'),
        expect_contains("macos cell ships headless platforms", macos, '["plugins/platforms/libqminimal.dylib", "plugins/platforms/libqoffscreen.dylib"]'),
        expect_contains("macos qmllint plugins are dylibs", macos_full, 'srcs = glob(["plugins/qmllint/*.dylib"]),'),
        expect_contains("macos runtime globs the framework binaries", macos, 'srcs = glob(["lib/*.framework/Versions/A/**"]),'),
        expect_contains("hub routes macos", hub, '":macos_arm64": "@dx_qt_macos_arm64_qtbase//:core"'),
        expect_equal("hub name", HUB_NAME, "dx_qt"),
        expect_equal("cell repository", cell_repository_name("linux_x86_64"), "dx_qt_linux_x86_64"),
        expect_equal("module repository", module_repository_name("linux_x86_64", "qtdeclarative"), "dx_qt_linux_x86_64_qtdeclarative"),
        expect_equal("hub target owners", {target: target_module(target) for target in ["licenses", "metatypes", "needs", "qml", "lrelease", "core", "runtime", "sbom"]}, {
            "core": "qtbase",
            "licenses": "qttools",
            "lrelease": "qttools",
            "metatypes": "qtdeclarative",
            "needs": "qtbase",
            "qml": "qtdeclarative",
            "runtime": "qttools",
            "sbom": "qttools",
        }),
        expect_contains("hub routes lrelease to qttools", hub, '":linux_x86_64": "@dx_qt_linux_x86_64_qttools//:lrelease"'),
        expect_contains("hub routes sbom to qttools", hub, '":linux_x86_64": "@dx_qt_linux_x86_64_qttools//:sbom"'),
        expect_contains("qml links qtbase across repositories", full, '    deps = ["@dx_qt_linux_x86_64_qtbase//:network", "@dx_qt_linux_x86_64_qtbase//:core"],'),
        expect_contains("quick links its own module and qtbase", full, '    deps = [":qml_meta", "@dx_qt_linux_x86_64_qtbase//:opengl", "@dx_qt_linux_x86_64_qtbase//:gui", ":qml", "@dx_qt_linux_x86_64_qtbase//:network", "@dx_qt_linux_x86_64_qtbase//:core"],'),
        expect_contains("module sbom adds the required module", full, 'srcs = glob(["sbom/*.spdx.json"]) + ["@dx_qt_linux_x86_64_qtbase//:sbom"],'),
        expect_contains("tools licenses chain through qtdeclarative", tools, 'srcs = glob(["licenses/**"], allow_empty = True) + ["@dx_qt_linux_x86_64_qtdeclarative//:licenses"],'),
        expect_contains("qml carries its module runtime", full, '    srcs = ["lib/libQt6Qml.so.6"],\n    data = [":runtime"],'),
        expect_false("qtbase libraries carry no module runtime", 'data = [":runtime"],\n    hdrs' in base),
        expect_false("full cell links no qtbase library", '    srcs = ["lib/libQt6Core.so.6"],' in full),
        expect_false("full cell holds no closure", 'name = "closure"' in full),
        expect_false("tools cell builds no qml", 'name = "qml",' in tools),
        expect_equal("hub targets", hub_targets(), [
            "core",
            "display_cocoa",
            "display_wayland",
            "display_xcb",
            "fonts",
            "gui",
            "licenses",
            "lrelease",
            "metatypes",
            "moc",
            "needs",
            "network",
            "platforms",
            "plugins_imageformats",
            "plugins_platformthemes",
            "plugins_tls",
            "qml",
            "qml_imports",
            "qmlformat",
            "qmllint",
            "qmltyperegistrar",
            "qtqml_qmldir",
            "quick",
            "quick_test",
            "rcc",
            "runtime",
            "sbom",
            "test",
            "uic",
            "widgets",
        ]),
        expect_contains("hub loads the Rust runtime rule", hub, 'load("//qt/private:defs.bzl", "qt_rust_runtime")\n'),
        expect_contains("hub declares the CXX-Qt runtime", hub, 'qt_rust_runtime(\n    name = "cxx_qt",\n    core = ":core",\n'),
        expect_contains("hub routes qmllint", hub, '":linux_x86_64": "@dx_qt_linux_x86_64_qtdeclarative//:qmllint"'),
        expect_contains("hub routes needs", hub, '":linux_x86_64": "@dx_qt_linux_x86_64_qtbase//:needs"'),
        expect_contains("base cell loads qt_needs", base, 'load("//qt/private/toolchain:needs.bzl", "qt_needs")\n'),
        expect_contains("base cell publishes its needs", base, 'qt_needs(\n    name = "needs",'),
        expect_contains("base cell needs carry the library table", base, '"libxcb.so.1": ["libXau.so.6"]'),
        expect_contains("hub routes arm64 qmllint", hub, '":linux_arm64": "@dx_qt_linux_arm64_qtdeclarative//:qmllint"'),
        expect_contains("arm64 core closure links zlib-ng", arm64, '"lib/libz.so.1"'),
        expect_false("arm64 core closure skips pcre", '"lib/libpcre.so.1"' in arm64),
        expect_contains("hub guards other platforms", hub, no_match_error()),
        expect_contains("no-match names a blocked cell", no_match_error(blocked_cells), "not qualified: windows_arm64 (pending (#6544))"),
        expect_true("windows arm64 archives resolve under their cell", "/windows_arm64/desktop/" in url_for("windows_arm64", "qtbase")),
        expect_equal("windows arm64 cell passes the pin checks", cell_errors("windows_arm64", CELLS["windows_arm64"]), []),
        expect_equal("a blocked cell leaves the qualified list", qualified_cells(blocked_cells), ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_x86_64"]),
        expect_contains("no-match names the qualified cells", no_match_error(), "qualified: linux_arm64, linux_x86_64, macos_arm64, windows_arm64, windows_x86_64;"),
        expect_contains("windows cell imports core", windows, '    interface_library = "lib/Qt6Core.lib",\n    shared_library = "bin/Qt6Core.dll",'),
        expect_contains("windows core depends on its import", windows, '    deps = [":core_import"'),
        expect_contains("windows cell launches moc", windows, 'qt_tool(\n    name = "moc",\n    program = "bin/moc.exe",'),
        expect_contains("windows cell loads qt_tool", windows, 'load("//qt/private/toolchain:tool.bzl", "qt_tool")'),
        expect_equal("no cell writes c launchers", [build for build in [windows, base, full, tools, macos, macos_full] if "launcher/" in build], []),
        expect_false("windows cell passes no library", '    library = "' in windows),
        expect_contains("base cell links core", base, '    srcs = ["lib/libQt6Core.so.6"],'),
        expect_false("base cell builds no qml", 'name = "qml",' in base),
        expect_false("base cell builds no qmllint", 'name = "qmllint",' in base),
        expect_contains("full cell launches qmllint", full, 'qt_tool(\n    name = "qmllint",\n    program = "bin/qmllint",\n    library = "lib/libQt6Core.so.6",'),
        expect_contains("qmllint carries its plugins", full, 'data = ["bin/qt.conf", ":plugins", ":qml_imports", ":runtime"],'),
        expect_contains("base cell launches moc from libexec", base, 'qt_tool(\n    name = "moc",\n    program = "libexec/moc",\n    library = "lib/libQt6Core.so.6",\n    data = [":runtime"],'),
        expect_contains("base cell launches rcc", base, 'qt_tool(\n    name = "rcc",\n    program = "libexec/rcc",\n    library = "lib/libQt6Core.so.6",'),
        expect_contains("base cell launches uic", base, 'qt_tool(\n    name = "uic",\n    program = "libexec/uic",\n    library = "lib/libQt6Core.so.6",'),
        expect_contains("linux cell loads qt_tool", base, 'load("//qt/private/toolchain:tool.bzl", "qt_tool")'),
        expect_false("linux cell loads no cc_binary", "cc_binary" in base),
        expect_contains("macos cell launches moc", macos, 'qt_tool(\n    name = "moc",\n    program = "libexec/moc",\n    data = [":runtime"],'),
        expect_contains("macos cell launches qmllint", macos_full, 'qt_tool(\n    name = "qmllint",\n    program = "bin/qmllint",\n    data = ["bin/qt.conf", ":plugins", ":qml_imports", ":runtime"],'),
        expect_false("macos cells pass no library", ('    library = "' in macos) or ('    library = "' in macos_full)),
        expect_contains("base cell links QtTest", base, '    srcs = ["lib/libQt6Test.so.6"],'),
        expect_contains("full cell ships metatypes", full, 'srcs = glob(["metatypes/*.json"]),'),
        expect_false("base cell builds no qmltyperegistrar", 'name = "qmltyperegistrar",' in base),
        expect_contains("full cell launches qmltyperegistrar", full, 'qt_tool(\n    name = "qmltyperegistrar",\n    program = "libexec/qmltyperegistrar",\n    library = "lib/libQt6Core.so.6",\n    data = [":runtime"],'),
        expect_contains("full cell ships qml headers", full, '"include/QtQml/**", "include/QtQmlIntegration/**"'),
        expect_false("full cell builds no lrelease", 'name = "lrelease",' in full),
        expect_contains("tools cell launches lrelease", tools, 'qt_tool(\n    name = "lrelease",\n    program = "bin/lrelease",\n    library = "lib/libQt6Core.so.6",\n    data = [":runtime"],'),
        expect_contains("base cell links widgets", base, '    srcs = ["lib/libQt6Widgets.so.6"],'),
        expect_contains("base cell defines the module macro", base, '    defines = ["QT_WIDGETS_LIB"],'),
        expect_contains("gui links its closure", base, '    deps = [":dbus", ":core", ":gui_closure"],'),
        expect_contains("gui closure links fontconfig", base, '        "lib/libfontconfig.so.1",'),
        expect_contains("base cell ships the pinned fonts", base, '"fonts/fonts.conf"'),
        expect_contains("base cell ships the xcb plugins", base, 'name = "display_xcb",\n    srcs = ["plugins/platforms/libqxcb.so", "plugins/xcbglintegrations/libqxcb-egl-integration.so", "plugins/xcbglintegrations/libqxcb-glx-integration.so"],'),
        expect_contains("base cell ships the wayland plugins", base, 'name = "display_wayland",\n    srcs = ["plugins/platforms/libqwayland.so", "plugins/wayland-decoration-client/libbradient.so", "plugins/wayland-graphics-integration-client/libqt-plugin-wayland-egl.so", "plugins/wayland-shell-integration/libxdg-shell.so"],'),
        expect_contains("base cell ships the tls plugins", base, 'name = "plugins_tls",\n    srcs = ["plugins/tls/libqcertonlybackend.so", "plugins/tls/libqopensslbackend.so"],'),
        expect_contains("arm64 cell ships the image format plugins", arm64, 'name = "plugins_imageformats",\n    srcs = ["plugins/imageformats/libqgif.so", "plugins/imageformats/libqico.so", "plugins/imageformats/libqjpeg.so"],'),
        expect_false("gui closure leaves display libraries unlinked", '"lib/libxcb-cursor.so.0"' in base),
        expect_contains("base cell ships headless platforms", base, '["plugins/platforms/libqminimal.so", "plugins/platforms/libqoffscreen.so"]'),
        expect_false("base cell builds no quick", '"lib/libQt6Quick.so.6"' in base),
        expect_contains("full cell links quick", full, '    srcs = ["lib/libQt6Quick.so.6"],'),
        expect_contains("full cell links quick_test", full, '    srcs = ["lib/libQt6QuickTest.so.6"],'),
        expect_false("full cell refuses nothing", "qt_unsupported(" in full),
        expect_false("closure leaves libstdc++ to the toolchain", '"lib/libstdc++.so.6"' in base),
        expect_true("closure links libgcc_s", '"lib/libgcc_s.so.1"' in base),
    ]

def qt_metadata_tests(name, size):
    """Declares the Qt SDK metadata test."""
    starlark_test(
        name = name,
        size = size,
        mode = "load",
        checks = _pin_checks() + _seam_checks() + _url_checks() + _request_checks() + _build_checks() + _hardening_checks() + _consumer_checks(),
    )

_CUSTOM = [str(Label(constraint)) for constraint in ["@platforms//os:linux", "@platforms//cpu:x86_64", "//qt/private/toolchain:custom"]]

def _spec(cell = "linux_x86_64"):
    return json.decode(json.encode(cell_spec(CELLS[cell])))

def _tag(spec, name = "custom", constraints = _CUSTOM, layout = "linux"):
    return struct(
        constraints = constraints,
        layout = layout,
        name = name,
        spec = spec if type(spec) == "string" else json.encode(spec),
    )

def _errors(spec, name = "custom", constraints = _CUSTOM):
    cells, errors = consumer_cells([_tag(spec, name, constraints)])
    return errors + pin_errors(effective_cells(cells))

def _hardening_checks():
    archive = _spec()
    archive["archives"]["qtbase"]["archive"] = archive["release"] + "../qtbase.7z"
    rpm = _spec()
    rpm["runtime"]["packages"][0]["file"] = "../" + rpm["runtime"]["packages"][0]["file"]
    name = _spec()
    name["runtime"]["packages"][0]["name"] = "../glib2"
    directory = _spec()
    directory["directory"] = "linux_x64/../../etc"
    rooted = _spec()
    rooted["directory"] = "/linux_x64"
    query = _spec()
    query["directory"] = "linux_x64?x=1"
    host = _spec()
    host["directory"] = "https://evil.example.com/qt"
    release = _spec()
    release["runtime"]["release"] = "9.6/../10"
    arch = _spec()
    arch["runtime"]["arch"] = "x86_64/x"
    library = _spec()
    library["runtime"]["packages"][0]["libraries"] = ["../../etc/passwd"]
    font = _spec()
    font["runtime"]["font"]["fonts"] = ["/etc/passwd"]
    license_dir = _spec()
    license_dir["runtime"]["packages"][0]["license_dir"] = "usr/share/licenses/.."
    text = _spec()
    text["runtime"]["license_texts"]["../escape"] = text["runtime"]["license_texts"]["pcre2/LICENCE"]
    first = _spec()["runtime"]["packages"][0]["name"]
    return [
        expect_contains("archive file is a plain name", _errors(archive), "cell 'custom' archive 'qtbase' file '" + archive["archives"]["qtbase"]["archive"] + "' is not a plain file name"),
        expect_contains("rpm file is a plain name", _errors(rpm), "runtime package '" + first + "' file '" + rpm["runtime"]["packages"][0]["file"] + "' is not a plain file name"),
        expect_contains("package name is plain", _errors(name), "runtime package '../glib2' name is not a plain package name"),
        expect_contains("directory has no parent segment", _errors(directory), "cell 'custom' directory 'linux_x64/../../etc' is not a relative url path"),
        expect_contains("directory is relative", _errors(rooted), "cell 'custom' directory '/linux_x64' is not a relative url path"),
        expect_contains("directory has no query", _errors(query), "cell 'custom' directory 'linux_x64?x=1' is not a relative url path"),
        expect_contains("directory names no host", _errors(host), "cell 'custom' directory 'https://evil.example.com/qt' is not a relative url path"),
        expect_contains("runtime release is a token", _errors(release), "cell 'custom' runtime release '9.6/../10' is not made of letters, digits, '.', '_' and '-'"),
        expect_contains("runtime arch is a token", _errors(arch), "cell 'custom' runtime arch 'x86_64/x' is not made of letters, digits, '.', '_' and '-'"),
        expect_contains("libraries are relative", _errors(library), "runtime package '" + first + "' path '../../etc/passwd' is not a relative path"),
        expect_contains("fonts are relative", _errors(font), "runtime package 'dejavu-sans-fonts' path '/etc/passwd' is not a relative path"),
        expect_contains("license directories are relative", _errors(license_dir), "runtime package '" + first + "' path 'usr/share/licenses/..' is not a relative path"),
        expect_contains("license texts are relative", _errors(text), "cell 'custom' license text '../escape' is not a relative path"),
    ]

def _consumer_checks():
    round_trip = []
    for cell in qualified_cells():
        entry, errors = cell_from_json(cell, _spec(cell), CELLS[cell].constraints, LAYOUTS[CELLS[cell].layout.os])
        round_trip.append(expect_equal(cell + " spec decodes cleanly", errors, []))
        round_trip.append(expect_true(cell + " spec round trips", entry == CELLS[cell]))
    sha = _spec()
    sha["archives"]["qtbase"]["sha256"] = "abc"
    seven = _spec()
    seven["archives"]["qtbase"]["archive"] = seven["archives"]["qtbase"]["archive"].removesuffix(".7z") + ".zip"
    release = _spec()
    release["release"] = "6.8.3-0-1"
    missing = _spec()
    missing["archives"].pop("qttools")
    unsorted = _spec()
    unsorted["runtime"]["packages"] = list(reversed(unsorted["runtime"]["packages"]))
    http = _spec()
    http["runtime"]["license_texts"]["pcre2/LICENCE"]["url"] = "http://example.com/LICENCE"
    repository = _spec()
    repository["runtime"]["packages"][0]["repository"] = "Extras"
    first = repository["runtime"]["packages"][0]["name"]
    unknown = _spec()
    unknown["extra"] = 1
    typed = _spec()
    typed["directory"] = 3
    fontless = _spec()
    fontless["runtime"].pop("font")
    url = _spec()
    url["runtime"]["packages"][0]["url"] = "https://example.com/x.rpm"
    needless = _spec()
    needless.pop("needs")
    bare = effective_cells(consumer_cells([_tag(needless, "custom_x86_64")])[0])
    table = _spec()
    table["needs"]["library"] = ["libxcb.so.1"]
    listed = _spec()
    listed["needs"]["plugin"] = {"a.so": "libxcb.so.1"}
    partial = _spec()
    partial["needs"].pop("plugin")
    pinned = [str(Label("@platforms//os:linux")), str(Label("@platforms//cpu:x86_64"))]
    windows = effective_cells(consumer_cells([_tag(_spec(), "windows_x86_64", ["@platforms//os:windows", "@platforms//cpu:x86_64"])])[0])
    custom = effective_cells(consumer_cells([_tag(_spec(), "custom_x86_64")])[0])
    active = qualified_cells(custom)
    hub = hub_build({cell: cell_repository_name(cell) for cell in active}, "//qt/private:defs.bzl", {cell: custom[cell].constraints for cell in active}, no_match_error(custom))
    return round_trip + [
        expect_equal("a clean consumer cell passes", _errors(_spec()), []),
        expect_equal("consumer sha256 is checked", _errors(sha), ["cell 'custom' archive 'qtbase' sha256 is not 64 hex characters"]),
        expect_equal("consumer archives are 7z", _errors(seven), ["cell 'custom' archive 'qtbase' is not a .7z archive"]),
        expect_contains("consumer release is checked", _errors(release), "cell 'custom' release '6.8.3-0-1' is not a 6.12.0 release"),
        expect_equal("consumer cells pin every module", _errors(missing), ["cell 'custom' pins no 'qttools' archive"]),
        expect_equal("consumer runtime packages are sorted", _errors(unsorted), ["cell 'custom' runtime packages are not sorted by name"]),
        expect_equal("consumer license texts use https", _errors(http), ["license text 'custom: pcre2/LICENCE' does not use https"]),
        expect_equal("consumer repositories are known", _errors(repository), ["runtime package '" + first + "' repository 'Extras' is not one of AppStream, BaseOS"]),
        expect_equal("consumer spec keys are known", _errors(unknown), ["cell 'custom' spec has unknown key 'extra'"]),
        expect_equal("consumer spec fields are typed", _errors(typed), ["cell 'custom' spec 'directory' is not a string"]),
        expect_equal("consumer runtime needs a font", _errors(fontless), ["cell 'custom' spec runtime is missing 'font'"]),
        expect_equal("consumer packages take no url", _errors(url), ["cell 'custom' spec runtime.packages[0] has unknown key 'url'"]),
        expect_equal("consumer needs are optional", _errors(needless), []),
        expect_equal("consumer needs tables are typed", _errors(table), ["cell 'custom' spec needs 'library' is not an object of string lists"]),
        expect_equal("consumer needs entries are string lists", _errors(listed), ["cell 'custom' spec needs 'plugin' is not an object of string lists"]),
        expect_equal("consumer needs carry every table", _errors(partial), ["cell 'custom' spec needs is missing 'plugin'"]),
        expect_equal("consumer cell names avoid needs", consumer_cells([_tag(_spec(), "needs")])[1], ["cell 'needs' name is taken by a @dx_qt target"]),
        expect_contains("consumer cell publishes its needs", cell_build("custom_x86_64", "qtbase", "@rules_cc//cc:defs.bzl", "//qt/private/toolchain:unsupported.bzl", "//qt/private/toolchain:needs.bzl", "//qt/private/toolchain:tool.bzl", custom), 'qt_needs(\n    name = "needs",'),
        expect_contains("a needless consumer cell refuses bundling", cell_build("custom_x86_64", "qtbase", "@rules_cc//cc:defs.bzl", "//qt/private/toolchain:unsupported.bzl", "//qt/private/toolchain:needs.bzl", "//qt/private/toolchain:tool.bzl", bare), "qt_unsupported(\n    name = \"needs\",\n    reason = \"cell 'custom_x86_64' spec carries no needs tables; qt_bundle cannot package it\","),
        expect_equal("consumer spec is JSON", _errors("{"), ["cell 'custom' spec is not a JSON object"]),
        expect_equal("consumer cell names are plain", consumer_cells([_tag(_spec(), "Bad-Name")])[1], ["cell 'Bad-Name' name is not made of lowercase letters, digits and '_'"]),
        expect_equal("consumer cell names avoid hub targets", consumer_cells([_tag(_spec(), "core")])[1], ["cell 'core' name is taken by a @dx_qt target"]),
        expect_equal("consumer layouts are known", consumer_cells([_tag(_spec(), layout = "bsd")])[1], ["cell 'custom' layout 'bsd' is not one of linux, macos, windows"]),
        expect_equal("consumer cells are declared once", consumer_cells([_tag(_spec()), _tag(_spec())])[1], ["cell 'custom' is declared twice"]),
        expect_equal("consumer constraints set the cell apart", consumer_cells([_tag(_spec(), constraints = pinned)])[1], ["cell 'custom' constraints match cell 'linux_x86_64'; add a constraint that sets it apart"]),
        expect_equal("a consumer cell replaces its pinned namesake", consumer_cells([_tag(_spec(), "linux_x86_64", ["@platforms//os:linux", "@platforms//cpu:x86_64"])])[1], []),
        expect_equal("an override qualifies a blocked cell", qualified_cells(windows), ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"]),
        expect_equal("a new consumer cell joins the qualified cells", active, ["custom_x86_64", "linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"]),
        expect_contains("hub routes the consumer cell", hub, '":custom_x86_64": "@dx_qt_custom_x86_64_qtbase//:core"'),
        expect_contains("hub matches the consumer constraint", hub, '        "%s",\n' % str(Label("//qt/private/toolchain:custom"))),
        expect_contains("consumer cell builds core", cell_build("custom_x86_64", "qtbase", "@rules_cc//cc:defs.bzl", "//qt/private/toolchain:unsupported.bzl", "//qt/private/toolchain:needs.bzl", "//qt/private/toolchain:tool.bzl", custom), '    srcs = ["lib/libQt6Core.so.6"],'),
    ]
