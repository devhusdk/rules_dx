"""Android SDK, NDK and packaging pin and selection coverage."""

load("//android/private/packaging:defs.bzl", "abi_transition_settings")
load("//android/private/packaging:repos.bzl", "abi_errors", "abi_platforms", "abis_for", "app_id_errors", "manifest_lib_name", "sdk_request_errors")
load("//android/private/packaging:validate.bzl", "android_aab_check_errors", "android_apk_manifest_errors", "android_apk_set_errors", "android_release_sign_errors", "rust_android_apk_errors")
load("//android/private/sdk:repos.bzl", "ANDROID_API_LEVEL", "BUILD_TOOLS", "BUILD_TOOLS_ARCHIVE_PREFIX", "BUILD_TOOLS_ARCHIVE_SEPARATOR", "BUILD_TOOLS_ARTIFACTS", "BUNDLETOOL_REPOSITORY", "BUNDLETOOL_SHA256", "DEFAULT_MIRROR", "DEFAULT_PLATFORM_LEVEL", "EMULATOR_ARTIFACTS", "NDK_ARTIFACTS", "PLATFORM_ARTIFACTS", "PLATFORM_CONSTRAINTS", "PLATFORM_TOOLS_ARCHIVE_PREFIX", "PLATFORM_TOOLS_ARTIFACTS", "REQUIRED_LICENSES", "app_sdk_layout", "app_sdk_substitutions", "artifact_errors", "build_tools_no_match_error", "build_tools_repositories", "build_tools_repository_name", "canonical_id_for", "default_request", "emulator_repository_name", "fetches_payload", "hub_build", "ndk_repository_name", "no_match_error", "package_repositories", "platform_repository_name", "platform_tools_repository_name", "request_errors", "select_request", "url_for")
load("//android/private/toolchain:repos.bzl", "toolchain_repo_errors")
load("//core/private/testing:defs.bzl", "expect_contains", "expect_equal", "expect_false", "expect_true", "starlark_test")

def _packaging_checks():
    checks = []
    checks.append(expect_equal("abis for tuples", abis_for(["device", "emulator"]), ["arm64-v8a", "x86_64"]))
    checks.append(expect_equal("abis skip unknown tuples", abis_for(["device", "watch"]), ["arm64-v8a"]))
    checks.append(expect_equal("known abi errors", abi_errors(["arm64-v8a", "x86_64"]), []))
    checks.append(expect_equal(
        "unknown abi errors",
        abi_errors(["mips"]),
        ["android_rust_apk: abi 'mips' is unknown: want arm64-v8a, x86_64"],
    ))
    checks.append(expect_equal(
        "duplicate abi errors",
        abi_errors(["arm64-v8a", "arm64-v8a"]),
        ["android_rust_apk: platforms holds duplicates"],
    ))
    checks.append(expect_equal("valid app id errors", app_id_errors("com.example.app"), []))
    checks.append(expect_equal(
        "short app id errors",
        app_id_errors("app"),
        ["android_rust_apk: app_id 'app' needs at least two dot-separated parts"],
    ))
    checks.append(expect_equal(
        "empty part app id errors",
        app_id_errors("com..app"),
        ["android_rust_apk: app_id 'com..app' holds an empty part"],
    ))
    checks.append(expect_equal(
        "leading digit app id errors",
        app_id_errors("com.1example.app"),
        ["android_rust_apk: app_id part '1example' must start with a letter"],
    ))
    checks.append(expect_equal(
        "dash app id errors",
        app_id_errors("com.exa-mple.app"),
        ["android_rust_apk: app_id part 'exa-mple' holds '-'"],
    ))
    checks.append(expect_equal("local sdk request", sdk_request_errors("/sdk", ["android-sdk-license"]), []))
    checks.append(expect_equal(
        "unlicensed sdk request",
        sdk_request_errors("/sdk", []),
        ["android_app_sdk: accept android-sdk-license before packaging"],
    ))
    checks.append(expect_equal("unset sdk request", sdk_request_errors("", []), []))
    checks.append(expect_equal("manifest lib name", manifest_lib_name("app_apk"), "app_apk_bin"))
    checks.append(expect_equal(
        "abi platforms keep order",
        abi_platforms(["arm64-v8a", "x86_64"]),
        [str(Label("//android:arm64-v8a")), str(Label("//android:x86_64"))],
    ))
    checks.append(expect_equal(
        "valid apk errors",
        rust_android_apk_errors("app_apk", "com.example.app", ["arm64-v8a"], 31, 1),
        [],
    ))
    checks.append(expect_true(
        "apk errors name app id abis api and version",
        len(rust_android_apk_errors("", "app", ["mips"], 29, 0)) == 5,
    ))
    checks.append(expect_equal(
        "valid manifest errors",
        android_apk_manifest_errors("com.example.app", 31, 1, "android.app.NativeActivity"),
        [],
    ))
    checks.append(expect_true(
        "manifest errors app id api version and activity",
        len(android_apk_manifest_errors("app", 29, 0, "")) == 4,
    ))
    checks.append(expect_equal("default sign errors", android_release_sign_errors(["v1", "v2", "v3"], 0), []))
    checks.append(expect_equal("min sdk sign errors", android_release_sign_errors(["v2"], 31), []))
    checks.append(expect_equal(
        "unknown scheme sign errors",
        android_release_sign_errors(["v9"], 0),
        ["android_sign: scheme 'v9' is unknown: want v1, v2, v3, v4"],
    ))
    checks.append(expect_equal(
        "empty scheme sign errors",
        android_release_sign_errors([], 0),
        ["android_sign: schemes must name at least one signature scheme"],
    ))
    checks.append(expect_equal(
        "duplicate scheme sign errors",
        android_release_sign_errors(["v2", "v2"], 0),
        ["android_sign: schemes holds duplicates"],
    ))
    checks.append(expect_equal(
        "v4 alone sign errors",
        android_release_sign_errors(["v4"], 0),
        ["android_sign: scheme v4 needs v2 or v3"],
    ))
    checks.append(expect_equal(
        "v1 and v4 sign errors",
        android_release_sign_errors(["v1", "v4"], 0),
        ["android_sign: scheme v4 needs v2 or v3"],
    ))
    checks.append(expect_equal("v2 and v4 sign errors", android_release_sign_errors(["v2", "v4"], 0), []))
    checks.append(expect_equal("v3 and v4 sign errors", android_release_sign_errors(["v3", "v4"], 0), []))
    checks.append(expect_equal(
        "unknown scheme with v4 sign errors",
        android_release_sign_errors(["v9", "v4"], 0),
        [
            "android_sign: scheme 'v9' is unknown: want v1, v2, v3, v4",
            "android_sign: scheme v4 needs v2 or v3",
        ],
    ))
    checks.append(expect_equal(
        "low min sdk sign errors",
        android_release_sign_errors(["v2"], 21),
        ["android_sign: min_sdk 21 is below 31"],
    ))
    checks.append(expect_equal("clean aab check", android_aab_check_errors(["arm64-v8a", "x86_64"], ["string/app_name"]), []))
    checks.append(expect_equal(
        "unknown abi aab check",
        android_aab_check_errors(["mips"], []),
        ["android_check: abi 'mips' is unknown: want arm64-v8a, x86_64"],
    ))
    checks.append(expect_equal(
        "malformed resource aab check",
        android_aab_check_errors([], ["app_name", "string/", "/app_name", "a/b/c"]),
        [
            "android_check: resource 'app_name' must be type/name",
            "android_check: resource 'string/' must be type/name",
            "android_check: resource '/app_name' must be type/name",
            "android_check: resource 'a/b/c' must be type/name",
        ],
    ))
    checks.append(expect_equal(
        "duplicate abi aab check",
        android_aab_check_errors(["x86_64", "x86_64"], []),
        ["android_check: platforms holds duplicates"],
    ))
    checks.append(expect_equal("abi transition keeps both flags", abi_transition_settings([], {"//command_line_option:android_platforms": ["a"], "@rules_android//flags:android_platforms": ["b"]}), {"//command_line_option:android_platforms": ["a"], "@rules_android//flags:android_platforms": ["b"]}))
    both = abi_transition_settings(["x86_64"], {})
    checks.append(expect_equal("abi transition writes native and starlark flag", both["//command_line_option:android_platforms"], both["@rules_android//flags:android_platforms"]))
    checks.append(expect_equal("abi transition writes one platform", len(both["//command_line_option:android_platforms"]), 1))
    checks.append(expect_equal("one aab and spec apk set", android_apk_set_errors("//:set", 1, 1), []))
    checks.append(expect_equal(
        "missing aab and spec apk set",
        android_apk_set_errors("//:set", 0, 2),
        [
            "android_apk_set: '//:set' aab built 0 aab files, want exactly one",
            "android_apk_set: '//:set' device_spec names 2 json files, want exactly one",
        ],
    ))
    return checks

def android_packaging_tests(name, size):
    """Instantiates the application packaging selection tests."""
    starlark_test(
        name = name,
        size = size,
        mode = "load",
        checks = _packaging_checks(),
    )

def _artifact(base, **kwargs):
    return struct(**{key: kwargs.get(key, getattr(base, key)) for key in [
        "anchor",
        "archive",
        "directory",
        "sha1",
        "sha256",
        "size",
    ]})

def _request(**kwargs):
    base = struct(
        accept_licenses = list(REQUIRED_LICENSES),
        api_level = ANDROID_API_LEVEL,
        enabled = True,
        extra_packages = [],
        mirror = "",
    )
    return struct(**{key: kwargs.get(key, getattr(base, key)) for key in [
        "accept_licenses",
        "api_level",
        "enabled",
        "extra_packages",
        "mirror",
    ]})

def _android_checks():
    checks = []
    checks.append(expect_true(
        "bundletool sha256 is 64 lowercase hex characters",
        len(BUNDLETOOL_SHA256) == 64 and len([c for c in BUNDLETOOL_SHA256.elems() if c not in "0123456789abcdef"]) == 0,
    ))
    checks.append(expect_equal("artifact errors", artifact_errors(), []))
    checks.append(expect_equal("windows hosts share the x64 archive", NDK_ARTIFACTS["windows_arm64"], NDK_ARTIFACTS["windows_x86_64"]))
    checks.append(expect_equal("macos hosts share the universal archive", NDK_ARTIFACTS["macos_x86_64"], NDK_ARTIFACTS["macos_arm64"]))
    artifact = NDK_ARTIFACTS["linux_x86_64"]
    checks.append(expect_equal("ndk repository", ndk_repository_name("linux_x86_64"), "dx_android_ndk_linux_x86_64"))
    checks.append(expect_equal(
        "short sha256 fails",
        artifact_errors({"linux_x86_64": _artifact(artifact, sha256 = artifact.sha256[1:])}),
        ["artifact 'linux_x86_64' sha256 is not 64 hex characters"],
    ))
    checks.append(expect_contains(
        "non-hex sha256 fails",
        "; ".join(artifact_errors({"linux_x86_64": _artifact(artifact, sha256 = "g" * 64)})),
        "sha256 is not 64 hex characters",
    ))
    checks.append(expect_true("ndk https url", url_for(artifact).startswith("https://")))
    checks.append(expect_equal(
        "ndk default url",
        url_for(artifact),
        DEFAULT_MIRROR + "/android-ndk-r27-linux.zip",
    ))
    checks.append(expect_equal(
        "ndk mirror url",
        url_for(artifact, "https://mirror.example.com/android"),
        "https://mirror.example.com/android/android-ndk-r27-linux.zip",
    ))
    checks.append(expect_equal(
        "ndk cache identity",
        canonical_id_for(url_for(artifact)),
        "dx-android-ndk-archive:" + DEFAULT_MIRROR + "/android-ndk-r27-linux.zip",
    ))
    tools = BUILD_TOOLS_ARTIFACTS["linux_x86_64"]
    checks.append(expect_equal("build-tools artifact errors", artifact_errors(BUILD_TOOLS_ARTIFACTS, BUILD_TOOLS_ARCHIVE_PREFIX, True, BUILD_TOOLS_ARCHIVE_SEPARATOR), []))
    checks.append(expect_equal(
        "build-tools short sha256 fails",
        artifact_errors({"linux_x86_64": _artifact(tools, sha256 = tools.sha256[1:])}, BUILD_TOOLS_ARCHIVE_PREFIX, True, BUILD_TOOLS_ARCHIVE_SEPARATOR),
        ["artifact 'linux_x86_64' sha256 is not 64 hex characters"],
    ))
    checks.append(expect_equal(
        "build-tools wrong archive fails",
        artifact_errors({"linux_x86_64": _artifact(tools, archive = "build-tools_r33_linux.zip")}, BUILD_TOOLS_ARCHIVE_PREFIX, True, BUILD_TOOLS_ARCHIVE_SEPARATOR),
        ["artifact 'linux_x86_64' archive is 'build-tools_r33_linux.zip', want the pinned 'build-tools_r35_linux.zip'"],
    ))
    checks.append(expect_equal(
        "build-tools archive with a dash separator is rejected",
        artifact_errors({"linux_x86_64": _artifact(tools, archive = "build-tools_r35-linux.zip")}, BUILD_TOOLS_ARCHIVE_PREFIX, True, BUILD_TOOLS_ARCHIVE_SEPARATOR),
        ["artifact 'linux_x86_64' archive is 'build-tools_r35-linux.zip', want the pinned 'build-tools_r35_linux.zip'"],
    ))
    checks.append(expect_equal("ndk keeps the dash separator", artifact_errors(), []))
    checks.append(expect_equal(
        "build-tools are not an ndk",
        artifact_errors(BUILD_TOOLS_ARTIFACTS),
        [
            "artifact 'linux_x86_64' archive is 'build-tools_r35_linux.zip', want the pinned 'android-ndk-r27-linux.zip'",
            "artifact 'macos_arm64' archive is 'build-tools_r35_macosx.zip', want the pinned 'android-ndk-r27-darwin.zip'",
            "artifact 'windows_x86_64' archive is 'build-tools_r35_windows.zip', want the pinned 'android-ndk-r27-windows.zip'",
        ],
    ))
    checks.append(expect_equal("build-tools repository", build_tools_repository_name("linux_x86_64"), "dx_android_build_tools_linux_x86_64"))
    checks.append(expect_equal("build-tools repositories", build_tools_repositories(), {
        "linux_x86_64": "dx_android_build_tools_linux_x86_64",
        "macos_arm64": "dx_android_build_tools_macos_arm64",
        "macos_x86_64": "dx_android_build_tools_macos_arm64",
        "windows_arm64": "dx_android_build_tools_windows_x86_64",
        "windows_x86_64": "dx_android_build_tools_windows_x86_64",
    }))
    checks.append(expect_equal(
        "build-tools cache identity",
        canonical_id_for(url_for(tools), "build-tools"),
        "dx-android-build-tools-archive:" + DEFAULT_MIRROR + "/build-tools_r35_linux.zip",
    ))
    checks.append(expect_contains("build-tools no-match names the version", build_tools_no_match_error(), "build-tools 35.0.0"))
    checks.append(expect_contains("build-tools no-match names the hosts", build_tools_no_match_error(), "linux_x86_64, macos_arm64, macos_x86_64, windows_arm64, windows_x86_64"))
    checks.append(expect_equal(
        "ndk constraints",
        PLATFORM_CONSTRAINTS["linux_x86_64"],
        ["@platforms//os:linux", "@platforms//cpu:x86_64"],
    ))
    checks.append(expect_contains("no-match names the qualified host", no_match_error(), "linux_x86_64"))
    checks.append(expect_contains("no-match names the release", no_match_error(), "r27"))
    checks.append(expect_equal("default request is clean", request_errors(default_request()), []))
    root = _request(api_level = 31, extra_packages = ["emulator"])
    dep = _request(api_level = 33, extra_packages = ["platform-tools"], mirror = "https://dep.example.com")
    checks.append(expect_equal("root tag wins over a dependency tag", select_request([root], [dep], default_request()).request, root))
    checks.append(expect_equal("root tag alone is taken", select_request([root], [], default_request()).request, root))
    checks.append(expect_equal(
        "two root tags fail",
        select_request([root, root], [dep], default_request()).error,
        "android: configure the Android SDK once",
    ))
    merged = select_request([], [dep, _request(extra_packages = ["platform-tools", "emulator"])], default_request())
    checks.append(expect_equal("dependency tags merge without a root tag", merged.error, ""))
    checks.append(expect_equal("dependency packages merge once each", merged.request.extra_packages, ["platform-tools", "emulator"]))
    checks.append(expect_equal("dependency api level is ignored", merged.request.api_level, default_request().api_level))
    checks.append(expect_equal("dependency mirror is ignored", merged.request.mirror, default_request().mirror))
    checks.append(expect_equal("no tag takes the default", select_request([], [], default_request()).request, default_request()))
    checks.append(expect_false("no request fetches nothing", fetches_payload([])))
    checks.append(expect_false("disabled request fetches nothing", fetches_payload([_request(enabled = False)])))
    checks.append(expect_true("default request fetches", fetches_payload([default_request()])))
    checks.append(expect_equal(
        "missing license fails",
        request_errors(_request(accept_licenses = [])),
        [
            'android: accept android-sdk-license before acquisition; add dx_licenses.accept(ids = ["android-sdk-license"]) to the root MODULE.bazel',
        ],
    ))
    checks.append(expect_equal(
        "plain http mirror fails",
        request_errors(_request(mirror = "http://mirror.example.com/android")),
        ["android: mirror 'http://mirror.example.com/android' must use https"],
    ))
    checks.append(expect_equal(
        "downgraded api level fails",
        request_errors(_request(api_level = 29)),
        ["android: api_level 29 is below 31"],
    ))
    checks.append(expect_equal(
        "pinned extra package fails",
        request_errors(_request(extra_packages = ["platforms;android-34"])),
        ["android: extra package 'platforms;android-34' must be one of platform-tools, emulator"],
    ))
    checks.append(expect_equal(
        "unknown extra package fails",
        request_errors(_request(extra_packages = ["anything"])),
        ["android: extra package 'anything' must be one of platform-tools, emulator"],
    ))
    checks.append(expect_equal(
        "repeated extra package fails",
        request_errors(_request(extra_packages = ["emulator", "emulator"])),
        ["android: extra package 'emulator' is listed twice"],
    ))
    checks.append(expect_equal("opt-in packages pass", request_errors(_request(extra_packages = ["platform-tools", "emulator"])), []))
    checks.append(expect_equal(
        "unpinned api level fails",
        request_errors(_request(api_level = 35)),
        ["android: api_level 35 is not pinned; want one of 31, 32, 33, 34"],
    ))
    checks.append(expect_equal(
        "downgraded api level fails",
        request_errors(_request(api_level = 29)),
        ["android: api_level 29 is below 31"],
    ))
    checks.append(expect_equal("pinned api level passes", request_errors(_request(api_level = 32)), []))
    checks.append(expect_equal("default api level is zero", default_request().api_level, 0))
    checks.append(expect_equal("platform artifact errors", artifact_errors(PLATFORM_ARTIFACTS, "", False), []))
    checks.append(expect_equal("platform-tools artifact errors", artifact_errors(PLATFORM_TOOLS_ARTIFACTS, PLATFORM_TOOLS_ARCHIVE_PREFIX), []))
    checks.append(expect_equal("emulator artifact errors", artifact_errors(EMULATOR_ARTIFACTS, ""), []))
    checks.append(expect_false("no windows arm64 emulator", "windows_arm64" in EMULATOR_ARTIFACTS))
    checks.append(expect_contains(
        "wrong platform archive fails",
        "; ".join(artifact_errors({31: _artifact(PLATFORM_ARTIFACTS[31], archive = "platform-32_r01.zip")}, "", False)),
        "want one starting with 'platform-31'",
    ))
    checks.append(expect_equal("platform repository", platform_repository_name(), "dx_android_platform"))
    checks.append(expect_equal("platform-tools repository", platform_tools_repository_name("linux_x86_64"), "dx_android_platform_tools_linux_x86_64"))
    checks.append(expect_equal("emulator repository", emulator_repository_name("linux_x86_64"), "dx_android_emulator_linux_x86_64"))
    checks.append(expect_equal("platform cache identity", canonical_id_for("u", "platform"), "dx-android-platform-archive:u"))
    checks.append(expect_equal("disabled request has no repositories", package_repositories(_request(enabled = False)), {}))
    default_repos = package_repositories(default_request())
    checks.append(expect_equal("default platform repository", str(default_repos["platform"]), '{34: "dx_android_platform"}'))
    checks.append(expect_false("default request skips opt-in packages", "emulator" in default_repos or "platform_tools" in default_repos))
    checks.append(expect_true("api_level changes what is fetched", package_repositories(_request(api_level = 31)) != default_repos))
    checks.append(expect_equal("api_level selects the platform", str(package_repositories(_request(api_level = 31))["platform"]), '{31: "dx_android_platform"}'))
    checks.append(expect_true(
        "extra_packages changes what is fetched",
        package_repositories(_request(extra_packages = ["platform-tools"])) != default_repos,
    ))
    checks.append(expect_equal(
        "platform-tools repositories",
        package_repositories(_request(extra_packages = ["platform-tools"]))["platform_tools"],
        {
            "linux_x86_64": "dx_android_platform_tools_linux_x86_64",
            "macos_arm64": "dx_android_platform_tools_macos_arm64",
            "macos_x86_64": "dx_android_platform_tools_macos_arm64",
            "windows_arm64": "dx_android_platform_tools_windows_x86_64",
            "windows_x86_64": "dx_android_platform_tools_windows_x86_64",
        },
    ))
    checks.append(expect_equal(
        "emulator repositories",
        package_repositories(_request(extra_packages = ["emulator"]))["emulator"],
        {
            "linux_x86_64": "dx_android_emulator_linux_x86_64",
            "macos_arm64": "dx_android_emulator_macos_arm64",
            "macos_x86_64": "dx_android_emulator_macos_x86_64",
            "windows_x86_64": "dx_android_emulator_windows_x86_64",
        },
    ))
    checks.append(expect_equal(
        "disabled hub selects nothing",
        hub_build({}, {}, BUNDLETOOL_REPOSITORY),
        "\n".join([
            "config_setting(",
            '    name = "linux_arm64",',
            "    constraint_values = [",
            '        "@platforms//os:linux",',
            '        "@platforms//cpu:aarch64",',
            "    ],",
            ")",
            "config_setting(",
            '    name = "linux_x86_64",',
            "    constraint_values = [",
            '        "@platforms//os:linux",',
            '        "@platforms//cpu:x86_64",',
            "    ],",
            ")",
            "config_setting(",
            '    name = "macos_arm64",',
            "    constraint_values = [",
            '        "@platforms//os:macos",',
            '        "@platforms//cpu:aarch64",',
            "    ],",
            ")",
            "config_setting(",
            '    name = "macos_x86_64",',
            "    constraint_values = [",
            '        "@platforms//os:macos",',
            '        "@platforms//cpu:x86_64",',
            "    ],",
            ")",
            "config_setting(",
            '    name = "windows_arm64",',
            "    constraint_values = [",
            '        "@platforms//os:windows",',
            '        "@platforms//cpu:aarch64",',
            "    ],",
            ")",
            "config_setting(",
            '    name = "windows_x86_64",',
            "    constraint_values = [",
            '        "@platforms//os:windows",',
            '        "@platforms//cpu:x86_64",',
            "    ],",
            ")",
            "",
            "filegroup(",
            '    name = "no_sdk_host",',
            "    srcs = [],",
            '    target_compatible_with = ["' + str(Label("@platforms//:incompatible")) + '", "' + str(Label("//core/platforms:android_unsupported")) + '"],',
            ")",
            "",
            "filegroup(",
            '    name = "ndk",',
            "    srcs = [],",
            '    visibility = ["//visibility:public"],',
            ")",
            "",
            "filegroup(",
            '    name = "zipalign",',
            "    srcs = [],",
            '    visibility = ["//visibility:public"],',
            ")",
            "",
            "filegroup(",
            '    name = "aapt",',
            "    srcs = [],",
            '    visibility = ["//visibility:public"],',
            ")",
            "",
            "filegroup(",
            '    name = "dexdump",',
            "    srcs = [],",
            '    visibility = ["//visibility:public"],',
            ")",
            "",
            "filegroup(",
            '    name = "apksigner_jar",',
            "    srcs = [],",
            '    visibility = ["//visibility:public"],',
            ")",
            "",
            "alias(",
            '    name = "bundletool_jar",',
            '    actual = "@dx_android_bundletool//file",',
            '    visibility = ["//visibility:public"],',
            ")",
            "",
            "filegroup(",
            '    name = "android_jar",',
            "    srcs = [],",
            '    visibility = ["//visibility:public"],',
            ")",
            "",
            "filegroup(",
            '    name = "adb",',
            "    srcs = [],",
            '    visibility = ["//visibility:public"],',
            ")",
            "",
            "filegroup(",
            '    name = "emulator",',
            "    srcs = [],",
            '    visibility = ["//visibility:public"],',
            ")",
            "",
        ]),
    ))
    pinned = app_sdk_layout(_request(api_level = 0), "linux_x86_64")
    checks.append(expect_equal("app sdk dirs", [entry.dest for entry in pinned], ["build-tools/" + BUILD_TOOLS, "platforms/android-%d" % DEFAULT_PLATFORM_LEVEL, "platform-tools"]))
    checks.append(expect_equal("app sdk platform archive", pinned[1].artifact.archive, PLATFORM_ARTIFACTS[34].archive))
    leveled = app_sdk_layout(_request(api_level = 33), "linux_x86_64")
    checks.append(expect_equal("app sdk leveled dirs", [entry.dest for entry in leveled], ["build-tools/" + BUILD_TOOLS, "platforms/android-33", "platform-tools"]))
    checks.append(expect_equal("app sdk leveled platform archive", leveled[1].artifact.archive, PLATFORM_ARTIFACTS[33].archive))
    checks.append(expect_equal("app sdk disabled", app_sdk_layout(_request(enabled = False), "linux_x86_64"), []))
    macos_x64_sdk = app_sdk_layout(_request(api_level = 0), "macos_x86_64")
    checks.append(expect_equal("app sdk macos x86_64 takes the universal build-tools", macos_x64_sdk[0].artifact, BUILD_TOOLS_ARTIFACTS["macos_arm64"]))
    checks.append(expect_equal("app sdk macos x86_64 takes the universal platform-tools", macos_x64_sdk[2].artifact, PLATFORM_TOOLS_ARTIFACTS["macos_arm64"]))
    checks.append(expect_equal("app sdk linux arm64", app_sdk_layout(_request(api_level = 0), "linux_arm64"), []))
    checks.append(expect_equal("app sdk substitutions", app_sdk_substitutions(_request(api_level = 33)), {
        "__api_levels__": '"33"',
        "__build_tools_directory__": "35.0.0",
        "__build_tools_version__": "35.0.0",
        "__default_api_level__": "33",
        "__system_image_dirs__": "",
    }))
    return checks

def android_metadata_tests(name, size):
    """Declares the Android acquisition inventory pin test."""
    starlark_test(
        name = name,
        size = size,
        mode = "load",
        checks = _android_checks(),
    )

def _toolchain_checks():
    checks = []
    checks.append(expect_equal(
        "enabled selection is clean",
        toolchain_repo_errors("27.0.12077973", 31, "shared"),
        [],
    ))
    checks.append(expect_equal(
        "zero api is clean",
        toolchain_repo_errors("27.2.12479018", 0, "static"),
        [],
    ))
    checks.append(expect_equal(
        "other lineage fails",
        toolchain_repo_errors("26.3.11579264", 31, "shared"),
        ["android: ndk revision '26.3.11579264' is outside r27"],
    ))
    checks.append(expect_equal(
        "downgraded api fails",
        toolchain_repo_errors("27.0.12077973", 29, "shared"),
        ["android_ndk_toolchain: api_level 29 is below 31"],
    ))
    checks.append(expect_equal(
        "unknown runtime fails",
        toolchain_repo_errors("27.0.12077973", 31, "system"),
        ["android: cxx_runtime 'system' is unknown: want shared, static, none"],
    ))
    return checks

def android_toolchain_tests(name, size):
    """Declares the Android NDK toolchain selection pin test."""
    starlark_test(
        name = name,
        size = size,
        mode = "load",
        checks = _toolchain_checks(),
    )
