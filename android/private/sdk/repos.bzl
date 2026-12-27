"""Android SDK pins, request selection and hub repositories."""

load("//core:cells.bzl", "unsupported")
load("//core:host.bzl", "host_cell")
load("//core:module_tags.bzl", "merged_list", "only_tag")
load("//core:platform_table.bzl", "exe_suffix", "platform_constraints", "platform_key", "platform_name")
load("//core/modules:platform_keys.bzl", "HOST_PLATFORMS")
load("//core/pins:dx_android.bzl", "DATA")

visibility(["//android/private/library", "//android/private/packaging", "//android/private/platforms", "//android/private/toolchain", "//android/tests"])

ANDROID_NDK_RELEASE = "r27"

DEFAULT_PLATFORM_LEVEL = 34

SDK_PLATFORM = "android-%d" % DEFAULT_PLATFORM_LEVEL

BUILD_TOOLS = "35.0.0"

PLATFORM_TOOLS = "37.0.1"

BUNDLETOOL_VERSION = "1.15.5"

BUNDLETOOL_REPOSITORY = "dx_android_bundletool"

DEFAULT_MIRROR = "https://dl.google.com/android/repository"

REQUIRED_LICENSES = ["android-sdk-license"]

OPT_IN_PACKAGES = [
    "platform-tools",
    "emulator",
]

_PINS = DATA["archives"]

BUNDLETOOL_SHA256 = _PINS["bundletool-all-" + BUNDLETOOL_VERSION + ".jar"]["sha256"]

NDK_ARTIFACTS = {
    "linux_x86_64": struct(
        anchor = "source.properties",
        archive = "android-ndk-r27-linux.zip",
        directory = "android-ndk-r27",
        sha256 = _PINS["android-ndk-r27-linux.zip"]["sha256"],
    ),
    "macos_arm64": struct(
        anchor = "source.properties",
        archive = "android-ndk-r27-darwin.zip",
        directory = "android-ndk-r27",
        sha256 = _PINS["android-ndk-r27-darwin.zip"]["sha256"],
    ),
    "macos_x86_64": struct(
        anchor = "source.properties",
        archive = "android-ndk-r27-darwin.zip",
        directory = "android-ndk-r27",
        sha256 = _PINS["android-ndk-r27-darwin.zip"]["sha256"],
    ),
    "windows_arm64": struct(
        anchor = "source.properties",
        archive = "android-ndk-r27-windows.zip",
        directory = "android-ndk-r27",
        sha256 = _PINS["android-ndk-r27-windows.zip"]["sha256"],
    ),
    "windows_x86_64": struct(
        anchor = "source.properties",
        archive = "android-ndk-r27-windows.zip",
        directory = "android-ndk-r27",
        sha256 = _PINS["android-ndk-r27-windows.zip"]["sha256"],
    ),
}

NDK_PREBUILT = {host: "toolchains/llvm/prebuilt/" + platform_name(host, "ndk") for host in NDK_ARTIFACTS}

NDK_TOOL_SUFFIX = {host: exe_suffix(platform_key(host)[0] == "windows") for host in NDK_ARTIFACTS}

BUILD_TOOLS_ARTIFACTS = {
    "linux_x86_64": struct(
        anchor = "source.properties",
        archive = "build-tools_r35_linux.zip",
        directory = "android-15",
        sha256 = _PINS["build-tools_r35_linux.zip"]["sha256"],
    ),
    "macos_arm64": struct(
        anchor = "source.properties",
        archive = "build-tools_r35_macosx.zip",
        directory = "android-15",
        sha256 = _PINS["build-tools_r35_macosx.zip"]["sha256"],
    ),
    "windows_x86_64": struct(
        anchor = "source.properties",
        archive = "build-tools_r35_windows.zip",
        directory = "android-15",
        sha256 = _PINS["build-tools_r35_windows.zip"]["sha256"],
    ),
}

PLATFORM_ARTIFACTS = {
    31: struct(
        anchor = "android.jar",
        archive = "platform-31_r01.zip",
        directory = "android-12",
        sha256 = _PINS["platform-31_r01.zip"]["sha256"],
    ),
    32: struct(
        anchor = "android.jar",
        archive = "platform-32_r01.zip",
        directory = "android-12",
        sha256 = _PINS["platform-32_r01.zip"]["sha256"],
    ),
    33: struct(
        anchor = "android.jar",
        archive = "platform-33-ext3_r03.zip",
        directory = "android-13",
        sha256 = _PINS["platform-33-ext3_r03.zip"]["sha256"],
    ),
    34: struct(
        anchor = "android.jar",
        archive = "platform-34-ext7_r03.zip",
        directory = "android-34",
        sha256 = _PINS["platform-34-ext7_r03.zip"]["sha256"],
    ),
}

PLATFORM_TOOLS_ARTIFACTS = {
    "linux_x86_64": struct(
        anchor = "adb",
        archive = "platform-tools_r37.0.1-linux.zip",
        directory = "platform-tools",
        sha256 = _PINS["platform-tools_r37.0.1-linux.zip"]["sha256"],
    ),
    "macos_arm64": struct(
        anchor = "adb",
        archive = "platform-tools_r37.0.1-darwin.zip",
        directory = "platform-tools",
        sha256 = _PINS["platform-tools_r37.0.1-darwin.zip"]["sha256"],
    ),
    "windows_x86_64": struct(
        anchor = "adb.exe",
        archive = "platform-tools_r37.0.1-win.zip",
        directory = "platform-tools",
        sha256 = _PINS["platform-tools_r37.0.1-win.zip"]["sha256"],
    ),
}

EMULATOR_ARTIFACTS = {
    "linux_x86_64": struct(
        anchor = "emulator",
        archive = "emulator-linux_x64-16428233.zip",
        directory = "emulator",
        sha256 = _PINS["emulator-linux_x64-16428233.zip"]["sha256"],
    ),
    "macos_arm64": struct(
        anchor = "emulator",
        archive = "emulator-darwin_aarch64-16428233.zip",
        directory = "emulator",
        sha256 = _PINS["emulator-darwin_aarch64-16428233.zip"]["sha256"],
    ),
    "macos_x86_64": struct(
        anchor = "emulator",
        archive = "emulator-darwin_x64-16428233.zip",
        directory = "emulator",
        sha256 = _PINS["emulator-darwin_x64-16428233.zip"]["sha256"],
    ),
    "windows_x86_64": struct(
        anchor = "emulator.exe",
        archive = "emulator-windows_x64-16428233.zip",
        directory = "emulator",
        sha256 = _PINS["emulator-windows_x64-16428233.zip"]["sha256"],
    ),
}

NDK_ARCHIVE_PREFIX = "android-ndk-" + ANDROID_NDK_RELEASE

BUILD_TOOLS_ARCHIVE_PREFIX = "build-tools_r" + BUILD_TOOLS.split(".")[0]

BUILD_TOOLS_ARCHIVE_SEPARATOR = "_"

PLATFORM_TOOLS_ARCHIVE_PREFIX = "platform-tools_r" + PLATFORM_TOOLS

SDK_HOSTS = {
    "linux_x86_64": "linux_x86_64",
    "macos_arm64": "macos_arm64",
    "macos_x86_64": "macos_arm64",
    "windows_arm64": "windows_x86_64",
    "windows_x86_64": "windows_x86_64",
}

PLATFORM_CONSTRAINTS = {host: platform_constraints(host) for host in SDK_HOSTS}

SDK_UNSUPPORTED_HOSTS = {host: platform_constraints(host) for host in HOST_PLATFORMS if host not in SDK_HOSTS}

HUB_NAME = "dx_android_sdk"

APP_SDK_HUB_NAME = "dx_androidsdk"

APP_SDK_FILES_NAME = APP_SDK_HUB_NAME + "_files"

APP_SDK_FORWARDED = [
    "sdk",
    "sdk-%d",
    "sdk-dummy",
    "files",
    "fail",
    "d8_jar_import",
    "aapt_binary",
    "aapt2",
    "aapt2_binary",
    "aidl_binary",
    "zipalign",
    "zipalign_binary",
    "apksigner",
    "core-for-system-modules-jar",
    "org_apache_http_legacy",
    "org_apache_http_legacy-%d",
    "legacy_test-%d",
    "android_car",
    "android_car-%d",
    "adb",
    "platform-tools/adb",
    "dexdump",
    "emulator",
    "sdk_path",
    "build_tools_libs",
    "d8_compat_dx",
    "dx_binary",
    "main_dex_list_creator",
    "generate_main_dex_list",
]

_NDK_REPOSITORY_PREFIX = "dx_android_ndk_"

_BUILD_TOOLS_REPOSITORY_PREFIX = "dx_android_build_tools_"

_PLATFORM_REPOSITORY = "dx_android_platform"

_PLATFORM_TOOLS_REPOSITORY_PREFIX = "dx_android_platform_tools_"

_EMULATOR_REPOSITORY_PREFIX = "dx_android_emulator_"

_ARTIFACT_KEYS = [
    "anchor",
    "archive",
    "directory",
    "sha256",
]

_HEX = "0123456789abcdef"

def ndk_repository_name(platform):
    """Returns the repository name one platform's NDK is acquired into."""
    return _NDK_REPOSITORY_PREFIX + platform

def ndk_repositories():
    """Returns the host-keyed NDK repository names, one repository per archive."""
    return {host: ndk_repository_name(SDK_HOSTS[host]) for host in sorted(NDK_ARTIFACTS.keys())}

def build_tools_repository_name(platform):
    """Returns the repository name one platform's build-tools are acquired into."""
    return _BUILD_TOOLS_REPOSITORY_PREFIX + platform

def build_tools_repositories():
    """Returns the host-keyed build-tools repository names."""
    return {host: build_tools_repository_name(SDK_HOSTS[host]) for host in sorted(SDK_HOSTS.keys())}

def platform_repository_name():
    """Returns the repository name the requested platform is acquired into."""
    return _PLATFORM_REPOSITORY

def platform_tools_repository_name(host):
    """Returns the repository name one host's platform-tools are acquired into."""
    return _PLATFORM_TOOLS_REPOSITORY_PREFIX + host

def platform_tools_repositories():
    """Returns the host-keyed platform-tools repository names."""
    return {host: platform_tools_repository_name(SDK_HOSTS[host]) for host in sorted(SDK_HOSTS.keys())}

def emulator_repository_name(host):
    """Returns the repository name one host's emulator is acquired into."""
    return _EMULATOR_REPOSITORY_PREFIX + host

def bundletool_url():
    """Returns the download URL of the pinned bundletool jar."""
    return ("https://github.com/google/bundletool/releases/download/" + BUNDLETOOL_VERSION +
            "/bundletool-all-" + BUNDLETOOL_VERSION + ".jar")

def no_match_error():
    """Returns the diagnostic for an execution platform with no qualified NDK."""
    return ("rules_dx: no pinned Android NDK " + ANDROID_NDK_RELEASE + " artifact for this execution " +
            "platform; want one of " + ", ".join(sorted(NDK_ARTIFACTS.keys())))

def build_tools_no_match_error():
    """Returns the diagnostic for a platform with no qualified build-tools."""
    return ("rules_dx: no pinned Android build-tools " + BUILD_TOOLS + " artifact for this " +
            "platform; want one of " + ", ".join(sorted(SDK_HOSTS.keys())))

def artifact_errors(artifacts = NDK_ARTIFACTS, prefix = NDK_ARCHIVE_PREFIX, hosted = True, separator = "-"):
    """Returns one error string per pinned artifact that is not ready to download."""
    errors = []
    for key in sorted(artifacts.keys()):
        platform = str(key)
        if hosted and key not in PLATFORM_CONSTRAINTS:
            errors.append("artifact '" + platform + "' names no platform constraints")
        artifact = artifacts[key]
        missing = [name for name in _ARTIFACT_KEYS if getattr(artifact, name, "") == ""]
        if len(missing) > 0:
            errors.append("artifact '" + platform + "' is missing " + ", ".join(missing))
            continue
        if not hosted:
            expected = "platform-" + platform
            if not artifact.archive.startswith(expected):
                errors.append("artifact '" + platform + "' archive is '" + artifact.archive +
                              "', want one starting with '" + expected + "'")
        elif prefix != "":
            expected = prefix + separator + _release_suffix(platform, prefix)
            if artifact.archive != expected:
                errors.append("artifact '" + platform + "' archive is '" + artifact.archive +
                              "', want the pinned '" + expected + "'")
        if len(artifact.sha256) != 64 or len([c for c in artifact.sha256.elems() if c not in _HEX]) > 0:
            errors.append("artifact '" + platform + "' sha256 is not 64 hex characters")
    return errors

def _release_suffix(platform, prefix):
    """Returns the upstream file suffix for one qualified execution platform."""
    parts = platform.split("_", 1)
    if parts[0] == "linux":
        return "linux.zip"
    if parts[0] == "macos":
        return "macosx.zip" if prefix == BUILD_TOOLS_ARCHIVE_PREFIX else "darwin.zip"
    if parts[0] == "windows" and prefix == PLATFORM_TOOLS_ARCHIVE_PREFIX:
        return "win.zip"
    return parts[0] + ".zip"

def url_for(artifact, mirror = ""):
    """Returns the download URL one pinned artifact lives at."""
    base = mirror if mirror != "" else DEFAULT_MIRROR
    return base + "/" + artifact.archive

def canonical_id_for(url, kind = "ndk"):
    """Returns the stable cache identity for one pinned download URL."""
    return "dx-android-" + kind + "-archive:" + url

def default_request():
    """Returns the opt-in request enabling the qualified host NDK."""
    return struct(
        accept_licenses = list(REQUIRED_LICENSES),
        api_level = 0,
        enabled = True,
        extra_packages = [],
        mirror = "",
        use_android_home = False,
    )

def select_request(modules, default):
    """Returns the acquisition request of the root module's android.toolchain tag, else the default plus the extra_packages of every dependency."""
    tag = only_tag(modules, "android", "toolchain")
    chosen = tag or default
    return struct(
        accept_licenses = default.accept_licenses,
        api_level = chosen.api_level,
        enabled = chosen.enabled,
        extra_packages = list(tag.extra_packages) if tag else merged_list(modules, "toolchain", "extra_packages", OPT_IN_PACKAGES),
        mirror = chosen.mirror,
        use_android_home = chosen.use_android_home,
    )

def license_errors(request):
    """Returns the error for each required license the request leaves unaccepted."""
    missing = [name for name in REQUIRED_LICENSES if name not in request.accept_licenses]
    if len(missing) == 0:
        return []
    quoted = ['"' + name + '"' for name in missing]
    return [
        "android: accept " + ", ".join(missing) + " before acquisition; " +
        "add dx_licenses.accept(ids = [" + ", ".join(quoted) + "]) to the root MODULE.bazel",
    ]

def request_errors(request):
    """Returns one error string per rejected field of one acquisition request."""
    errors = []
    if not request.enabled:
        return errors
    if request.api_level != 0 and request.api_level not in PLATFORM_ARTIFACTS and not request.use_android_home:
        levels = ", ".join([str(level) for level in sorted(PLATFORM_ARTIFACTS.keys())])
        errors.append("android: api_level " + str(request.api_level) + " is not pinned; want one of " + levels)
    seen = []
    for package in request.extra_packages:
        if package not in OPT_IN_PACKAGES:
            errors.append("android: extra package '" + package + "' must be one of " + ", ".join(OPT_IN_PACKAGES))
        elif package in seen:
            errors.append("android: extra package '" + package + "' is listed twice")
        seen.append(package)
    errors.extend(license_errors(request))
    if request.mirror != "" and not request.mirror.startswith("https://"):
        errors.append("android: mirror '" + request.mirror + "' must use https")
    return errors

def sdk_level(request):
    """Returns the platform API level one request resolves to."""
    return request.api_level if request.api_level != 0 else DEFAULT_PLATFORM_LEVEL

def newest_build_tools(versions):
    """Returns the newest release of versions that rules_android can build with, or an empty string."""
    parsed = [
        ([int(part) for part in version.split(".")], version)
        for version in versions
        if all([part.isdigit() for part in version.split(".")])
    ]
    floor = [int(part) for part in BUILD_TOOLS.split(".")]
    return max([([0], "")] + [entry for entry in parsed if entry[0] >= floor])[1]

def app_sdk_layout(request, host):
    """Returns the SDK directories rules_android's @androidsdk is assembled from on one host."""
    if not request.enabled or host not in SDK_HOSTS:
        return []
    level = sdk_level(request)
    host = SDK_HOSTS[host]
    return [
        struct(dest = "build-tools/" + BUILD_TOOLS, kind = "build-tools", artifact = BUILD_TOOLS_ARTIFACTS[host]),
        struct(dest = "platforms/android-%d" % level, kind = "platform", artifact = PLATFORM_ARTIFACTS[level]),
        struct(dest = "platform-tools", kind = "platform-tools", artifact = PLATFORM_TOOLS_ARTIFACTS[host]),
    ]

def app_sdk_substitutions(level, build_tools = BUILD_TOOLS):
    """Returns the template keys rules_android's SDK BUILD template takes."""
    level = str(level)
    return {
        "__api_levels__": '"' + level + '"',
        "__build_tools_directory__": build_tools,
        "__build_tools_version__": build_tools,
        "__default_api_level__": level,
        "__system_image_dirs__": "",
    }

def app_sdk_hub_build(files_repo, level):
    """Returns the @androidsdk BUILD file that registers toolchains without fetching files_repo."""
    lines = [
        'load("@bazel_skylib//rules:common_settings.bzl", "string_flag")',
        'load("@platforms//host:constraints.bzl", "HOST_CONSTRAINTS")',
        "",
        'package(default_visibility = ["//visibility:public"])',
        "",
        'toolchain_type(name = "sdk_toolchain_type")',
        "",
        "config_feature_flag(",
        '    name = "true",',
        '    allowed_values = ["true", "false"],',
        '    default_value = "true",',
        ")",
        "",
        "config_setting(",
        '    name = "always_true",',
        '    flag_values = {":true": "true"},',
        ")",
        "",
        "config_setting(",
        '    name = "always_false",',
        '    flag_values = {":true": "false"},',
        ")",
        "",
        "alias(",
        '    name = "has_androidsdk",',
        '    actual = ":always_true",',
        ")",
        "",
        "string_flag(",
        '    name = "api_level",',
        '    build_setting_default = "%d",' % level,
        '    values = ["%d"],' % level,
        ")",
        "",
        "config_setting(",
        '    name = "api_%d_enabled",' % level,
        '    flag_values = {":api_level": "%d"},' % level,
        ")",
        "",
        "toolchain(",
        '    name = "sdk-toolchain",',
        "    exec_compatible_with = HOST_CONSTRAINTS,",
        '    target_settings = [":api_%d_enabled"],' % level,
        '    toolchain = "@%s//:sdk-%d",' % (files_repo, level),
        '    toolchain_type = ":sdk_toolchain_type",',
        ")",
        "",
        "toolchain(",
        '    name = "sdk-dummy-toolchain",',
        '    toolchain = "@%s//:sdk-dummy",' % files_repo,
        '    toolchain_type = ":sdk_toolchain_type",',
        ")",
        "",
        "alias(",
        '    name = "sdk-%d-toolchain",' % level,
        '    actual = ":sdk-toolchain",',
        ")",
    ]
    for name in APP_SDK_FORWARDED:
        target = name % level if "%d" in name else name
        lines.extend([
            "",
            "alias(",
            '    name = "%s",' % target,
            '    actual = "@%s//:%s",' % (files_repo, target),
            ")",
        ])
    return "\n".join(lines) + "\n"

def package_repositories(request):
    """Returns {kind: {host_or_level: repository}} for the packages one request fetches."""
    if not request.enabled:
        return {}
    level = sdk_level(request)
    repos = {
        "build_tools": build_tools_repositories(),
        "ndk": ndk_repositories(),
        "platform": {level: APP_SDK_FILES_NAME if request.use_android_home else platform_repository_name()},
    }
    if "platform-tools" in request.extra_packages:
        repos["platform_tools"] = platform_tools_repositories()
    if "emulator" in request.extra_packages:
        repos["emulator"] = {host: emulator_repository_name(host) for host in sorted(EMULATOR_ARTIFACTS.keys())}
    return repos

def _hub_target(lines, name, repos, actual, error, absent = []):
    """Appends one hub alias, or an empty filegroup when nothing is acquired."""
    if len(repos) > 0:
        lines.append("alias(")
        lines.append('    name = "%s",' % name)
        lines.append("    actual = select({")
        for platform in sorted(repos.keys()):
            lines.append('        ":%s": "@%s//:%s",' % (platform, repos[platform], actual))
        for platform in sorted(SDK_UNSUPPORTED_HOSTS.keys()):
            lines.append('        ":%s": ":no_sdk_host",' % platform)
        for platform in absent:
            lines.append('        ":%s": ":not_offered",' % platform)
        lines.append("    }, no_match_error = \"%s\")," % error)
        lines.append('    visibility = ["//visibility:public"],')
        lines.append(")")
    else:
        lines.append("filegroup(")
        lines.append('    name = "%s",' % name)
        lines.append("    srcs = [],")
        lines.append('    visibility = ["//visibility:public"],')
        lines.append(")")

def _hub_alias(lines, name, label):
    """Appends one plain hub alias, or an empty filegroup when there is no label."""
    if label != "":
        lines.append("alias(")
        lines.append('    name = "%s",' % name)
        lines.append('    actual = "%s",' % label)
        lines.append('    visibility = ["//visibility:public"],')
        lines.append(")")
    else:
        lines.append("filegroup(")
        lines.append('    name = "%s",' % name)
        lines.append("    srcs = [],")
        lines.append('    visibility = ["//visibility:public"],')
        lines.append(")")

def package_no_match_error(package, hosts):
    """Returns the diagnostic for a platform with no pinned opt-in package."""
    return "rules_dx: no pinned Android " + package + " artifact for this platform; want one of " + ", ".join(sorted(hosts))

def hub_build(ndk_repos, build_tools_repos, bundletool_repo, *, platform_repo = "", platform_tools_repos = {}, emulator_repos = {}):
    """Returns the hub BUILD file for one acquisition state."""
    if bundletool_repo == "":
        fail("rules_dx: hub_build needs the bundletool repository name")
    lines = []
    constraints = PLATFORM_CONSTRAINTS | SDK_UNSUPPORTED_HOSTS
    for platform in sorted(constraints.keys()):
        lines.append("config_setting(")
        lines.append('    name = "%s",' % platform)
        lines.append("    constraint_values = [")
        for constraint in constraints[platform]:
            lines.append('        "%s",' % constraint)
        lines.append("    ],")
        lines.append(")")
    lines.append("")
    lines.append("filegroup(")
    lines.append('    name = "no_sdk_host",')
    lines.append("    srcs = [],")
    lines.append("    target_compatible_with = %s," % unsupported("android"))
    lines.append(")")
    lines.append("")
    lines.append("filegroup(")
    lines.append('    name = "not_offered",')
    lines.append("    srcs = [],")
    lines.append(")")
    lines.append("")
    _hub_target(lines, "ndk", ndk_repos, "ndk_anchor", no_match_error())
    lines.append("")
    _hub_target(lines, "zipalign", build_tools_repos, "zipalign", build_tools_no_match_error())
    lines.append("")
    _hub_target(lines, "aapt", build_tools_repos, "aapt", build_tools_no_match_error())
    lines.append("")
    _hub_target(lines, "dexdump", build_tools_repos, "dexdump", build_tools_no_match_error())
    lines.append("")
    _hub_target(lines, "apksigner_jar", build_tools_repos, "apksigner_jar", build_tools_no_match_error())
    lines.append("")
    _hub_alias(lines, "bundletool_jar", "@%s//file" % bundletool_repo)
    lines.append("")
    _hub_alias(lines, "android_jar", "@%s//:android_jar" % platform_repo if platform_repo != "" else "")
    lines.append("")
    _hub_target(lines, "adb", platform_tools_repos, "adb", package_no_match_error("platform-tools", SDK_HOSTS.keys()))
    lines.append("")
    _hub_target(lines, "emulator", emulator_repos, "emulator", package_no_match_error("emulator", EMULATOR_ARTIFACTS.keys()), absent = [host for host in sorted(SDK_HOSTS) if host not in EMULATOR_ARTIFACTS])
    return "\n".join(lines) + "\n"

_EMPTY_SDK_TARGET = """filegroup(
    name = "sdk",
    srcs = [":error_message"],
)"""

def unavailable_hub_build(empty_template, rule_bzl):
    """Returns rules_android's empty SDK BUILD with :sdk as a ToolchainInfo target and an error stub per missing forwarded name."""
    if empty_template.count(_EMPTY_SDK_TARGET) != 1:
        fail("android: rules_android's empty SDK template no longer declares :sdk as a filegroup")
    sdk = 'unavailable_android_sdk(name = "sdk")'
    build = 'load("%s", "unavailable_android_sdk")\n\n' % rule_bzl + empty_template.replace(_EMPTY_SDK_TARGET, sdk)

    stubs = [
        'filegroup(\n    name = "%s",\n    srcs = [":error_message"],\n)\n' % name
        for name in APP_SDK_FORWARDED
        if "%d" not in name and 'name = "%s"' % name not in build
    ]
    return build + "".join(["\n" + stub for stub in stubs])

def _android_app_sdk_hub_repo_impl(ctx):
    if ctx.attr.build == "" or host_cell(ctx) not in SDK_HOSTS:
        empty = ctx.read(Label("@rules_android//rules/android_sdk_repository:empty.template.bzl"))
        ctx.file("BUILD.bazel", unavailable_hub_build(empty, str(Label("//android/private/sdk:unavailable.bzl"))))
    else:
        ctx.file("BUILD.bazel", ctx.attr.build)
    return ctx.repo_metadata(reproducible = True)

android_app_sdk_hub_repo = repository_rule(
    implementation = _android_app_sdk_hub_repo_impl,
    attrs = {
        "build": attr.string(doc = "BUILD file of the @androidsdk hub, empty when no SDK is configured."),
    },
)
