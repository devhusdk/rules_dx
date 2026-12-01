"""Android SDK, NDK and packaging pin and selection coverage."""

load("//android/private/packaging:defs.bzl", "abi_transition_settings")
load("//android/private/packaging:repos.bzl", "ABI_PLATFORMS", "APP_SDK_API_LEVEL", "APP_SDK_BUILD_TOOLS", "APP_SDK_LICENSES", "APP_SDK_PLATFORM", "APP_SDK_REPOSITORY", "KNOWN_ABIS", "TUPLE_ABIS", "abi_errors", "abi_platforms", "abis_for", "app_id_errors", "manifest_lib_name", "sdk_request_errors")
load("//android/private/packaging:validate.bzl", "android_aab_check_errors", "android_apk_manifest_errors", "android_apk_set_errors", "android_release_sign_errors", "rust_android_apk_errors")
load("//android/private/sdk:repos.bzl", "ANDROID_API_LEVEL", "ANDROID_NDK_RELEASE", "ANDROID_NDK_REVISION", "ANDROID_TARGET", "APP_SDK_FORWARDED", "BUILD_TOOLS", "BUILD_TOOLS_ARCHIVE_PREFIX", "BUILD_TOOLS_ARCHIVE_SEPARATOR", "BUILD_TOOLS_ARTIFACTS", "BUNDLETOOL_REPOSITORY", "BUNDLETOOL_SHA256", "BUNDLETOOL_VERSION", "DEFAULT_MIRROR", "DEFAULT_PLATFORM_LEVEL", "EMULATOR_ARTIFACTS", "EMULATOR_BUILD", "HUB_NAME", "NDK_ARTIFACTS", "OPT_IN_PACKAGES", "PLATFORM_ARTIFACTS", "PLATFORM_CONSTRAINTS", "PLATFORM_TOOLS", "PLATFORM_TOOLS_ARCHIVE_PREFIX", "PLATFORM_TOOLS_ARTIFACTS", "REQUIRED_LICENSES", "SDK_PACKAGES", "SDK_PLATFORM", "app_sdk_hub_build", "app_sdk_layout", "app_sdk_substitutions", "artifact_errors", "build_tools_build", "build_tools_no_match_error", "build_tools_repositories", "build_tools_repository_name", "bundletool_url", "canonical_id_for", "default_request", "emulator_build", "emulator_repository_name", "fetches_payload", "hub_build", "ndk_build", "ndk_repositories", "ndk_repository_name", "no_match_error", "package_repositories", "platform_build", "platform_repository_name", "platform_tools_build", "platform_tools_repository_name", "request_errors", "select_request", "unavailable_hub_build", "url_for")
load("//android/private/toolchain:repos.bzl", "toolchain_build", "toolchain_repo_errors")
load("//core/private/testing:defs.bzl", "expect_contains", "expect_equal", "expect_false", "expect_true", "starlark_test")

def _packaging_checks():
    checks = []
    checks.append(expect_equal("sdk repository", APP_SDK_REPOSITORY, "dx_androidsdk"))
    checks.append(expect_equal("sdk platform", APP_SDK_PLATFORM, "android-34"))
    checks.append(expect_equal("sdk build tools", APP_SDK_BUILD_TOOLS, "35.0.0"))
    checks.append(expect_equal("sdk api level", APP_SDK_API_LEVEL, 31))
    checks.append(expect_equal("sdk licenses", APP_SDK_LICENSES, ["android-sdk-license"]))
    checks.append(expect_equal("known abis", KNOWN_ABIS, ["arm64-v8a", "x86_64"]))
    checks.append(expect_equal("device abi", TUPLE_ABIS["device"], "arm64-v8a"))
    checks.append(expect_equal("emulator abi", TUPLE_ABIS["emulator"], "x86_64"))
    checks.append(expect_equal(
        "abi platforms",
        ABI_PLATFORMS,
        {"arm64-v8a": str(Label("//android:arm64-v8a")), "x86_64": str(Label("//android:x86_64"))},
    ))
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
    checks.append(expect_equal("ndk revision", ANDROID_NDK_REVISION, "27.0.12077973"))
    checks.append(expect_equal("ndk release", ANDROID_NDK_RELEASE, "r27"))
    checks.append(expect_equal("api level", ANDROID_API_LEVEL, 31))
    checks.append(expect_equal("target", ANDROID_TARGET, "aarch64-linux-android"))
    checks.append(expect_equal("platform", SDK_PLATFORM, "android-34"))
    checks.append(expect_equal("build tools", BUILD_TOOLS, "35.0.0"))
    checks.append(expect_equal("default platform level", DEFAULT_PLATFORM_LEVEL, 34))
    checks.append(expect_equal("platform-tools version", PLATFORM_TOOLS, "37.0.1"))
    checks.append(expect_equal("emulator build", EMULATOR_BUILD, "16428233"))
    checks.append(expect_equal("bundletool version", BUNDLETOOL_VERSION, "1.15.5"))
    checks.append(expect_equal("bundletool repository", BUNDLETOOL_REPOSITORY, "dx_android_bundletool"))
    checks.append(expect_true(
        "bundletool sha256 is 64 lowercase hex characters",
        len(BUNDLETOOL_SHA256) == 64 and len([c for c in BUNDLETOOL_SHA256.elems() if c not in "0123456789abcdef"]) == 0,
    ))
    checks.append(expect_equal(
        "bundletool url",
        bundletool_url(),
        "https://github.com/google/bundletool/releases/download/1.15.5/bundletool-all-1.15.5.jar",
    ))
    checks.append(expect_equal("hub name", HUB_NAME, "dx_android_sdk"))
    checks.append(expect_equal("required licenses", REQUIRED_LICENSES, ["android-sdk-license"]))
    checks.append(expect_equal("sdk packages", SDK_PACKAGES, [
        "platforms;android-34",
        "build-tools;35.0.0",
        "ndk;27.0.12077973",
    ]))
    checks.append(expect_equal("opt-in packages", OPT_IN_PACKAGES, ["platform-tools", "emulator"]))
    checks.append(expect_equal("supported hosts", sorted(NDK_ARTIFACTS.keys()), ["linux_x86_64", "macos_arm64", "macos_x86_64", "windows_arm64", "windows_x86_64"]))
    checks.append(expect_equal("artifact errors", artifact_errors(), []))
    checks.append(expect_equal("ndk repositories", ndk_repositories(), {
        "linux_x86_64": "dx_android_ndk_linux_x86_64",
        "macos_arm64": "dx_android_ndk_macos_arm64",
        "macos_x86_64": "dx_android_ndk_macos_x86_64",
        "windows_arm64": "dx_android_ndk_windows_arm64",
        "windows_x86_64": "dx_android_ndk_windows_x86_64",
    }))
    checks.append(expect_equal("windows ndk archive", NDK_ARTIFACTS["windows_x86_64"].archive, "android-ndk-r27-windows.zip"))
    checks.append(expect_equal("windows ndk sha256", NDK_ARTIFACTS["windows_x86_64"].sha256, "342ceafd7581ae26a0bd650a5e0bbcd0aa2ee15eadfd7508b3dedeb1372d7596"))
    checks.append(expect_equal("windows hosts share the x64 archive", NDK_ARTIFACTS["windows_arm64"], NDK_ARTIFACTS["windows_x86_64"]))
    checks.append(expect_equal("macos ndk archive", NDK_ARTIFACTS["macos_arm64"].archive, "android-ndk-r27-darwin.zip"))
    checks.append(expect_equal("macos hosts share the universal archive", NDK_ARTIFACTS["macos_x86_64"], NDK_ARTIFACTS["macos_arm64"]))
    checks.append(expect_equal("macos ndk sha256", NDK_ARTIFACTS["macos_arm64"].sha256, "2f2ef00b22fe22c1c9c78fda1b38ea7ffa6528e25eac0b70a92f8cb0093143be"))
    artifact = NDK_ARTIFACTS["linux_x86_64"]
    checks.append(expect_equal("ndk repository", ndk_repository_name("linux_x86_64"), "dx_android_ndk_linux_x86_64"))
    checks.append(expect_equal("ndk archive", artifact.archive, "android-ndk-r27-linux.zip"))
    checks.append(expect_equal("ndk directory", artifact.directory, "android-ndk-r27"))
    checks.append(expect_equal("ndk anchor", artifact.anchor, "source.properties"))
    checks.append(expect_equal("ndk size", artifact.size, 663957918))
    checks.append(expect_equal("ndk sha1", artifact.sha1, "5e5cd517bdb98d7e0faf2c494a3041291e71bdcc"))
    checks.append(expect_equal("ndk sha1 length", len(artifact.sha1), 40))
    checks.append(expect_equal("ndk sha256", artifact.sha256, "2f17eb8bcbfdc40201c0b36e9a70826fcd2524ab7a2a235e2c71186c302da1dc"))
    checks.append(expect_equal("ndk sha256 length", len(artifact.sha256), 64))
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
    checks.append(expect_equal("build-tools hosts", sorted(BUILD_TOOLS_ARTIFACTS.keys()), ["linux_x86_64", "macos_arm64", "windows_x86_64"]))
    mac_tools = BUILD_TOOLS_ARTIFACTS["macos_arm64"]
    checks.append(expect_equal(
        "macos build-tools pin",
        [mac_tools.anchor, mac_tools.archive, mac_tools.directory, mac_tools.sha1, mac_tools.sha256, mac_tools.size],
        ["source.properties", "build-tools_r35_macosx.zip", "android-15", "93ab8ce91230e067b5add4bfa79919c52b27f072", "530cdbd1ec315e1477624d7ed2f0f2962108d69f36eddba5894cef9ea2cedb48", 76857898],
    ))
    win_tools = BUILD_TOOLS_ARTIFACTS["windows_x86_64"]
    checks.append(expect_equal(
        "windows build-tools pin",
        [win_tools.anchor, win_tools.archive, win_tools.directory, win_tools.sha1, win_tools.sha256, win_tools.size],
        ["source.properties", "build-tools_r35_windows.zip", "android-15", "af059bb67cf7786f45ee0db85e2d24985df1b4b6", "5753c679a1b90bcf6fbc9945a2ce39dfb9e74f1df0831a1e1866ae5b594326f0", 59878107],
    ))
    mac_pt = PLATFORM_TOOLS_ARTIFACTS["macos_arm64"]
    checks.append(expect_equal(
        "macos platform-tools pin",
        [mac_pt.anchor, mac_pt.archive, mac_pt.directory, mac_pt.sha1, mac_pt.sha256, mac_pt.size],
        ["adb", "platform-tools_r37.0.1-darwin.zip", "platform-tools", "6ae73f4de6452dc57e62ec02b68eed92a4c21661", "ee39ad5967e95c2a07f04dbcbde96b1a0c916ba376096db5d2f498b7727a5d1d", 16110554],
    ))
    win_pt = PLATFORM_TOOLS_ARTIFACTS["windows_x86_64"]
    checks.append(expect_equal(
        "windows platform-tools pin",
        [win_pt.anchor, win_pt.archive, win_pt.directory, win_pt.sha1, win_pt.sha256, win_pt.size],
        ["adb.exe", "platform-tools_r37.0.1-win.zip", "platform-tools", "e03e78b1d80b396f1c3358e31251cb31740e1110", "45f4d63113e895ebde0c90f194099a4676b6ac653bd28d54314a9e022bbc1a99", 8044989],
    ))
    checks.append(expect_equal("build-tools archive prefix", BUILD_TOOLS_ARCHIVE_PREFIX, "build-tools_r35"))
    checks.append(expect_equal("build-tools archive", tools.archive, "build-tools_r35_linux.zip"))
    checks.append(expect_equal("build-tools directory", tools.directory, "android-15"))
    checks.append(expect_equal("build-tools anchor", tools.anchor, "source.properties"))
    checks.append(expect_equal("build-tools size", tools.size, 61958799))
    checks.append(expect_equal("build-tools sha1", tools.sha1, "2cfaa0bbb2336e9ec18ed3ecea84fa2e2af607bc"))
    checks.append(expect_equal("build-tools sha256", tools.sha256, "bd3a4966912eb8b30ed0d00b0cda6b6543b949d5ffe00bea54c04c81e1561d88"))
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
    checks.append(expect_equal("platform levels", sorted(PLATFORM_ARTIFACTS.keys()), [31, 32, 33, 34]))
    checks.append(expect_equal("platform artifact errors", artifact_errors(PLATFORM_ARTIFACTS, "", False), []))
    checks.append(expect_equal("platform-tools artifact errors", artifact_errors(PLATFORM_TOOLS_ARTIFACTS, PLATFORM_TOOLS_ARCHIVE_PREFIX), []))
    checks.append(expect_equal("emulator artifact errors", artifact_errors(EMULATOR_ARTIFACTS, ""), []))
    checks.append(expect_equal("platform-tools archive prefix", PLATFORM_TOOLS_ARCHIVE_PREFIX, "platform-tools_r37.0.1"))
    expected_platforms = {
        31: ("platform-31_r01.zip", "android-12", "ca5bcaa565cb37e9d287051d6dd0e49a5426ec29", "1d69fe1d7f9788d82ff3a374faf4f6ccc9d1d372aa84a86b5bcfb517523b0b3f", 56475526),
        32: ("platform-32_r01.zip", "android-12", "afae86ed55d29733d50996ffed832f2d1bd75b9a", "01d8da1c900e70fcf5da39767d5444e39928935b1a5927055ce749fc348ca7ae", 66108299),
        33: ("platform-33-ext3_r03.zip", "android-13", "394bc86d8d3452aa4d419b67743025a6fb2cd9d0", "b32b10f787867987f03ae8e101d217e053a9065b7136379fb353b388379aed1d", 67334237),
        34: ("platform-34-ext7_r03.zip", "android-34", "1f2e9478d6a7601425ceaa553311dc43191f103d", "16fdb74c55e59ae3ef52def135aec713508467bd56d7dabcd8c9be31fa8b20f3", 63180081),
    }
    for level in sorted(expected_platforms.keys()):
        want = expected_platforms[level]
        got = PLATFORM_ARTIFACTS[level]
        checks.append(expect_equal(
            "platform %d pin" % level,
            [got.anchor, got.archive, got.directory, got.sha1, got.sha256, got.size],
            ["android.jar"] + list(want),
        ))
    pt = PLATFORM_TOOLS_ARTIFACTS["linux_x86_64"]
    checks.append(expect_equal(
        "platform-tools pin",
        [pt.anchor, pt.archive, pt.directory, pt.sha1, pt.sha256, pt.size],
        ["adb", "platform-tools_r37.0.1-linux.zip", "platform-tools", "477254aa5f903c15cf51001717bdf347fb6b53e0", "d230f13842f60f782a8645f9c813f8f845bf36089ea7289f28c48f17979313f1", 9054187],
    ))
    em = EMULATOR_ARTIFACTS["linux_x86_64"]
    checks.append(expect_equal(
        "emulator pin",
        [em.anchor, em.archive, em.directory, em.sha1, em.sha256, em.size],
        ["emulator", "emulator-linux_x64-16428233.zip", "emulator", "cd7362ea55dfb86a418958138dc396e74165dd01", "b08fc43d8608d2955f607f1b287beb525041e730086bdca3af152accac3af9c1", 349654171],
    ))
    expected_emulators = {
        "macos_arm64": ("emulator", "emulator-darwin_aarch64-16428233.zip", "3af4fe44ce82b3d88ae5678a53735f27ad729c15", "f4c4a142bda54fcec064bdb32b51f19e25bae0a45ad019197ef968bf7a48979b", 416112708),
        "macos_x86_64": ("emulator", "emulator-darwin_x64-16428233.zip", "0c08fc22f41f2e63976f5503d593f821ff11e30b", "9fdae8c07ac92155aeb175835669ef9b12adf19130f5557792139fb4ebd01256", 488731099),
        "windows_x86_64": ("emulator.exe", "emulator-windows_x64-16428233.zip", "488ed747e82de7e9bb5247becd1ac043c7e5e85d", "3b524b6e0f1f5506d3d81af62ec9ce15b2a6f80f467e99574e167514ca181401", 455342868),
    }
    for host in sorted(expected_emulators.keys()):
        want = expected_emulators[host]
        got = EMULATOR_ARTIFACTS[host]
        checks.append(expect_equal(
            host + " emulator pin",
            [got.anchor, got.archive, got.directory, got.sha1, got.sha256, got.size],
            [want[0], want[1], "emulator", want[2], want[3], want[4]],
        ))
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
    enabled_hub = hub_build(
        {"linux_x86_64": "dx_android_ndk_linux_x86_64"},
        {"linux_x86_64": "dx_android_build_tools_linux_x86_64"},
        "dx_android_bundletool",
        platform_repo = "dx_android_platform",
    )
    checks.append(expect_contains("enabled hub aliases android_jar", enabled_hub, 'actual = "@dx_android_platform//:android_jar"'))
    checks.append(expect_false("enabled hub leaves adb empty", "@dx_android_platform_tools" in enabled_hub))
    checks.append(expect_contains("enabled hub keeps adb a target", enabled_hub, 'name = "adb"'))
    checks.append(expect_contains("enabled hub keeps emulator a target", enabled_hub, 'name = "emulator"'))
    opt_in_hub = hub_build(
        {},
        {},
        BUNDLETOOL_REPOSITORY,
        platform_tools_repos = {"linux_x86_64": "dx_android_platform_tools_linux_x86_64"},
        emulator_repos = {"linux_x86_64": "dx_android_emulator_linux_x86_64"},
    )
    checks.append(expect_contains("hub selects adb", opt_in_hub, '":linux_x86_64": "@dx_android_platform_tools_linux_x86_64//:adb"'))
    checks.append(expect_contains("hub selects emulator", opt_in_hub, '":linux_x86_64": "@dx_android_emulator_linux_x86_64//:emulator"'))
    checks.append(expect_contains("platform build exposes android.jar", platform_build("android.jar"), '"extracted/android.jar"'))
    checks.append(expect_contains("platform-tools build exposes adb", platform_tools_build("adb", "linux_x86_64"), '"extracted/adb"'))
    windows_adb = platform_tools_build("adb.exe", "windows_x86_64")
    checks.append(expect_contains("windows platform-tools build exposes adb.exe", windows_adb, 'srcs = ["extracted/adb.exe"]'))
    checks.append(expect_contains("windows platform-tools build ships AdbWinApi.dll", windows_adb, '"extracted/AdbWinApi.dll"'))
    checks.append(expect_contains("macos platform-tools build exposes adb", platform_tools_build("adb", "macos_arm64"), 'srcs = ["extracted/adb"]'))
    checks.append(expect_contains(
        "hub selects windows_x86_64 adb on windows_arm64",
        hub_build({}, {}, BUNDLETOOL_REPOSITORY, platform_tools_repos = package_repositories(_request(extra_packages = ["platform-tools"]))["platform_tools"]),
        '":windows_arm64": "@dx_android_platform_tools_windows_x86_64//:adb"',
    ))
    checks.append(expect_contains("emulator build ships its tree", emulator_build("emulator", "linux_x86_64"), 'glob(["extracted/**"])'))
    checks.append(expect_contains("windows emulator build exposes emulator.exe", emulator_build("emulator.exe", "windows_x86_64"), 'srcs = ["extracted/emulator.exe"]'))
    checks.append(expect_contains("macos emulator build exposes emulator", emulator_build("emulator", "macos_arm64"), 'srcs = ["extracted/emulator"]'))
    checks.append(expect_contains(
        "emulator hub names the pinned hosts",
        hub_build({}, {}, BUNDLETOOL_REPOSITORY, emulator_repos = package_repositories(_request(extra_packages = ["emulator"]))["emulator"]),
        "want one of linux_x86_64, macos_arm64, macos_x86_64, windows_x86_64",
    ))
    checks.append(expect_contains("enabled hub aliases the anchor", enabled_hub, "@dx_android_ndk_linux_x86_64//:ndk_anchor"))
    checks.append(expect_contains("enabled hub keeps the no-match guard", enabled_hub, "linux_x86_64"))
    checks.append(expect_contains("enabled hub aliases zipalign", enabled_hub, '":linux_x86_64": "@dx_android_build_tools_linux_x86_64//:zipalign"'))
    checks.append(expect_contains("enabled hub aliases aapt", enabled_hub, '":linux_x86_64": "@dx_android_build_tools_linux_x86_64//:aapt"'))
    checks.append(expect_contains("enabled hub aliases apksigner", enabled_hub, '":linux_x86_64": "@dx_android_build_tools_linux_x86_64//:apksigner_jar"'))
    checks.append(expect_contains("enabled hub guards build-tools", enabled_hub, build_tools_no_match_error()))
    checks.append(expect_contains("enabled hub aliases bundletool", enabled_hub, 'actual = "@dx_android_bundletool//file"'))
    tools_build = build_tools_build("source.properties", "linux_x86_64")
    checks.append(expect_contains("build-tools build exposes zipalign", tools_build, '"extracted/zipalign"'))
    checks.append(expect_contains("build-tools build exposes aapt", tools_build, '"extracted/aapt"'))
    checks.append(expect_contains("build-tools build ships libc++", tools_build, '"extracted/lib64/libc++.so"'))
    checks.append(expect_contains("build-tools build exposes apksigner", tools_build, '"extracted/lib/apksigner.jar"'))
    checks.append(expect_contains("build-tools build exposes the anchor", tools_build, '"extracted/source.properties"'))
    macos_tools = build_tools_build("source.properties", "macos_arm64")
    checks.append(expect_contains("macos build-tools build exposes zipalign", macos_tools, 'srcs = ["extracted/zipalign"]'))
    checks.append(expect_contains("macos build-tools build ships libc++", macos_tools, '"extracted/lib64/libc++.dylib"'))
    checks.append(expect_false("macos build-tools build ships no .so", ".so" in macos_tools))
    windows_tools = build_tools_build("source.properties", "windows_x86_64")
    checks.append(expect_contains("windows build-tools build exposes zipalign.exe", windows_tools, 'srcs = ["extracted/zipalign.exe"]'))
    checks.append(expect_contains("windows build-tools build exposes aapt.exe", windows_tools, 'srcs = ["extracted/aapt.exe"]'))
    checks.append(expect_contains("windows build-tools build exposes dexdump.exe", windows_tools, 'srcs = ["extracted/dexdump.exe"]'))
    checks.append(expect_contains("windows build-tools build exposes apksigner", windows_tools, '"extracted/lib/apksigner.jar"'))
    checks.append(expect_false("windows build-tools build ships no lib64", "lib64" in windows_tools))
    sdk_hub = hub_build({}, build_tools_repositories(), BUNDLETOOL_REPOSITORY)
    checks.append(expect_contains("hub selects macos zipalign", sdk_hub, '":macos_arm64": "@dx_android_build_tools_macos_arm64//:zipalign"'))
    checks.append(expect_contains("hub selects windows_x86_64 zipalign on windows_arm64", sdk_hub, '":windows_arm64": "@dx_android_build_tools_windows_x86_64//:zipalign"'))
    checks.append(expect_contains("hub declares linux_arm64", sdk_hub, 'name = "linux_arm64",'))
    checks.append(expect_contains("hub sends linux_arm64 to no sdk host", sdk_hub, '":linux_arm64": ":no_sdk_host"'))
    checks.append(expect_contains("hub keeps the build-tools no-match error", sdk_hub, build_tools_no_match_error()))
    checks.append(expect_contains("no sdk host is incompatible", sdk_hub, '"' + str(Label("@platforms//:incompatible")) + '", "' + str(Label("//core/platforms:android_unsupported")) + '"'))
    anchor_build = ndk_build("source.properties", "linux_x86_64")
    checks.append(expect_contains("ndk build exposes the anchor", anchor_build, "extracted/source.properties"))
    checks.append(expect_contains("ndk build declares runtime libs", anchor_build, 'name = "runtime_libs"'))
    checks.append(expect_contains("ndk build stages libxml2", anchor_build, "extracted/toolchains/llvm/prebuilt/linux-x86_64/lib/libxml2.so.2"))
    windows_build = ndk_build("source.properties", "windows_x86_64")
    checks.append(expect_contains("windows ndk exposes clang.exe", windows_build, '"extracted/toolchains/llvm/prebuilt/windows-x86_64/bin/clang.exe"'))
    checks.append(expect_contains("windows ndk exposes ld.lld.exe", windows_build, '"extracted/toolchains/llvm/prebuilt/windows-x86_64/bin/ld.lld.exe"'))
    checks.append(expect_contains("windows ndk stages libxml2.dll", windows_build, "extracted/toolchains/llvm/prebuilt/windows-x86_64/bin/libxml2.dll"))
    macos_build = ndk_build("source.properties", "macos_arm64")
    checks.append(expect_contains("macos ndk exposes darwin clang", macos_build, '"extracted/toolchains/llvm/prebuilt/darwin-x86_64/bin/clang"'))
    checks.append(expect_contains("macos ndk stages libxml2", macos_build, "extracted/toolchains/llvm/prebuilt/darwin-x86_64/lib/libxml2.2.dylib"))
    pinned = app_sdk_layout(_request(api_level = 0), "linux_x86_64")
    checks.append(expect_equal("app sdk dirs", [entry.dest for entry in pinned], ["build-tools/35.0.0", "platforms/android-34", "platform-tools"]))
    checks.append(expect_equal("app sdk build-tools archive", pinned[0].artifact.archive, "build-tools_r35_linux.zip"))
    checks.append(expect_equal("app sdk platform archive", pinned[1].artifact.archive, PLATFORM_ARTIFACTS[34].archive))
    leveled = app_sdk_layout(_request(api_level = 33), "linux_x86_64")
    checks.append(expect_equal("app sdk leveled dirs", [entry.dest for entry in leveled], ["build-tools/35.0.0", "platforms/android-33", "platform-tools"]))
    checks.append(expect_equal("app sdk leveled platform archive", leveled[1].artifact.archive, PLATFORM_ARTIFACTS[33].archive))
    checks.append(expect_equal("app sdk disabled", app_sdk_layout(_request(enabled = False), "linux_x86_64"), []))
    macos_sdk = app_sdk_layout(_request(api_level = 0), "macos_arm64")
    checks.append(expect_equal("app sdk macos build-tools archive", macos_sdk[0].artifact.archive, "build-tools_r35_macosx.zip"))
    checks.append(expect_equal("app sdk macos platform-tools archive", macos_sdk[2].artifact.archive, "platform-tools_r37.0.1-darwin.zip"))
    windows_arm_sdk = app_sdk_layout(_request(api_level = 0), "windows_arm64")
    checks.append(expect_equal("app sdk windows arm64 build-tools archive", windows_arm_sdk[0].artifact.archive, "build-tools_r35_windows.zip"))
    checks.append(expect_equal("app sdk windows arm64 platform-tools archive", windows_arm_sdk[2].artifact.archive, "platform-tools_r37.0.1-win.zip"))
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
    hub = app_sdk_hub_build("dx_androidsdk_files", 34)
    checks.append(expect_contains("app sdk hub forwards the sdk", hub, '"@dx_androidsdk_files//:sdk-34"'))
    checks.append(expect_contains("app sdk hub declares the toolchain", hub, 'name = "sdk-34-toolchain"'))
    checks.append(expect_contains("app sdk hub gates on its own api level", hub, '":api_34_enabled"'))
    checks.append(expect_contains("app sdk hub forwards adb", hub, 'name = "platform-tools/adb"'))
    checks.append(expect_false("app sdk hub globs nothing", "glob(" in hub))
    empty = 'toolchain_type(name = "sdk_toolchain_type")\n\nfilegroup(\n    name = "files",\n    srcs = [":error_message"],\n)\n\nfilegroup(\n    name = "sdk",\n    srcs = [":error_message"],\n)\n'
    unavailable = unavailable_hub_build(empty, "@rules_dx//android/private/sdk:unavailable.bzl")
    checks.append(expect_true("unavailable hub loads the toolchain rule first", unavailable.startswith('load("@rules_dx//android/private/sdk:unavailable.bzl", "unavailable_android_sdk")')))
    checks.append(expect_contains("unavailable hub declares :sdk with ToolchainInfo", unavailable, 'unavailable_android_sdk(name = "sdk")'))
    checks.append(expect_false("unavailable hub drops the :sdk filegroup", 'name = "sdk",' in unavailable))
    for target in [name for name in APP_SDK_FORWARDED if "%d" not in name]:
        checks.append(expect_true("unavailable hub declares :%s" % target, 'name = "%s"' % target in unavailable))
    checks.append(expect_equal("unavailable hub keeps the template's :files", unavailable.count('name = "files"'), 1))
    checks.append(expect_contains("unavailable hub stubs core-for-system-modules-jar over the error", unavailable, 'filegroup(\n    name = "core-for-system-modules-jar",\n    srcs = [":error_message"],\n)'))
    checks.append(expect_false("unavailable hub declares no level-suffixed target", "%d" in unavailable))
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
    pinned = toolchain_build({
        "linux_x86_64": struct(label = "@ndk_repo//", exec_root = "external/ndk_repo/extracted"),
        "windows_x86_64": struct(label = "@ndk_win//", exec_root = "external/ndk_win/extracted"),
    }, 31, "static")
    checks.append(expect_contains("pinned tools are labels", pinned, '"@ndk_repo//:clang", "@ndk_repo//:compiler_files"'))
    for host in ["linux_x86_64", "windows_x86_64"]:
        for kind in ["device", "emulator"]:
            checks.append(expect_contains("declares " + kind + " on " + host, pinned, 'name = "ndk_cc_toolchain_%s_%s",' % (kind, host)))
    checks.append(expect_contains("linux exec host", pinned, 'exec_compatible_with = ["@platforms//os:linux", "@platforms//cpu:x86_64"],'))
    checks.append(expect_contains("windows exec host", pinned, 'exec_compatible_with = ["@platforms//os:windows", "@platforms//cpu:x86_64"],'))
    checks.append(expect_contains("windows clang is its own ndk", pinned, 'clang = "@ndk_win//:clang"'))
    checks.append(expect_contains("windows resource dir", pinned, 'clang_resource_dir = "external/ndk_win/extracted/toolchains/llvm/prebuilt/windows-x86_64/lib/clang/18/include"'))
    checks.append(expect_contains("readelf follows the host", pinned, '":windows_x86_64": "@ndk_win//:llvm_readelf",'))
    checks.append(expect_contains("readelf defaults to no ndk host", pinned, '"//conditions:default": ":no_ndk_host",'))
    checks.append(expect_contains("declares no ndk host", pinned, 'name = "no_ndk_host",'))
    checks.append(expect_contains("no ndk host is incompatible", pinned, '"' + str(Label("@platforms//:incompatible")) + '", "' + str(Label("//core/platforms:android_unsupported")) + '"'))
    checks.append(expect_contains("device linker files", pinned, "@ndk_repo//:linker_files_aarch64-linux-android"))
    checks.append(expect_contains("emulator linker files", pinned, "@ndk_repo//:linker_files_x86_64-linux-android"))
    checks.append(expect_contains("linker stages ndk runtime libs", pinned, '"@ndk_repo//:runtime_libs"'))
    checks.append(expect_contains("clang version constant", pinned, 'clang_resource_dir = "external/ndk_repo/extracted/toolchains/llvm/prebuilt/linux-x86_64/lib/clang/18/include"'))
    checks.append(expect_contains("pinned clang is a label", pinned, 'clang = "@ndk_repo//:clang"'))
    checks.append(expect_contains("toolchains are gated", pinned, 'target_settings = ["' + str(Label("//config:toolchains_on")) + '"]'))
    checks.append(expect_true("pinned has no parent paths", "../" not in pinned))
    return checks

def android_toolchain_tests(name, size):
    """Declares the Android NDK toolchain selection pin test."""
    starlark_test(
        name = name,
        size = size,
        mode = "load",
        checks = _toolchain_checks(),
    )
