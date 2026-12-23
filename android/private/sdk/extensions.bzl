"""The android module extension."""

load("@bazel_tools//tools/build_defs/repo:http.bzl", "http_file")
load("//core:license.bzl", "accepted_ids")
load("//core:repo.bzl", "hub_repo")
load(":app_sdk_repo.bzl", "android_app_sdk_repo")
load(":build_tools_repo.bzl", "android_build_tools_repo")
load(":emulator_repo.bzl", "android_emulator_repo")
load(":ndk_repo.bzl", "android_ndk_repo")
load(":platform_repo.bzl", "android_platform_repo")
load(":platform_tools_repo.bzl", "android_platform_tools_repo")
load(":repos.bzl", "APP_SDK_FILES_NAME", "APP_SDK_HUB_NAME", "BUILD_TOOLS_ARCHIVE_PREFIX", "BUILD_TOOLS_ARCHIVE_SEPARATOR", "BUILD_TOOLS_ARTIFACTS", "BUNDLETOOL_REPOSITORY", "BUNDLETOOL_SHA256", "DEFAULT_MIRROR", "EMULATOR_ARTIFACTS", "HUB_NAME", "NDK_ARTIFACTS", "NDK_PREBUILT", "NDK_TOOL_SUFFIX", "PLATFORM_ARTIFACTS", "PLATFORM_TOOLS_ARCHIVE_PREFIX", "PLATFORM_TOOLS_ARTIFACTS", "SDK_HOSTS", "android_app_sdk_hub_repo", "app_sdk_hub_build", "app_sdk_layout", "app_sdk_substitutions", "artifact_errors", "build_tools_repository_name", "bundletool_url", "canonical_id_for", "default_request", "hub_build", "license_errors", "ndk_repository_name", "package_repositories", "platform_tools_repository_name", "request_errors", "sdk_level", "select_request", "url_for")

visibility(["//android"])

def _configure_tag(request, accept_licenses):
    return struct(
        accept_licenses = accept_licenses,
        api_level = request.api_level,
        enabled = request.enabled,
        extra_packages = list(request.extra_packages),
        mirror = request.mirror,
    )

def _declare(rule, name, artifact, kind, mirror, license_error, **kwargs):
    """Declares one pinned archive repository."""
    url = url_for(artifact, mirror)
    rule(
        name = name,
        anchor = artifact.anchor,
        archive = artifact.archive,
        canonical_id = canonical_id_for(url, kind),
        directory = artifact.directory,
        license_error = license_error,
        sha256 = artifact.sha256,
        url = url,
        **kwargs,
    )

def _declare_app_sdk(request, license_error):
    """Declares the @androidsdk replacement rules_android's SDK template builds on."""
    host_dirs = {}
    mirror = request.mirror if request.mirror != "" else DEFAULT_MIRROR
    for host in sorted(SDK_HOSTS.keys()):
        dirs = {}
        for entry in app_sdk_layout(request, host):
            url = url_for(entry.artifact, mirror)
            dirs[entry.dest] = [url, entry.artifact.sha256, canonical_id_for(url, entry.kind), entry.artifact.directory]
        if len(dirs) > 0:
            host_dirs[host] = json.encode(dirs)
    android_app_sdk_repo(
        name = APP_SDK_FILES_NAME,
        host_dirs = host_dirs,
        license_error = license_error,
        substitutions = app_sdk_substitutions(request),
    )
    android_app_sdk_hub_repo(
        name = APP_SDK_HUB_NAME,
        build = app_sdk_hub_build(APP_SDK_FILES_NAME, sdk_level(request)) if request.enabled else "",
    )

def _android_impl(module_ctx):
    if len(module_ctx.modules) == 0:
        fail("android: the extension is only reachable from a module graph")
    errors = (
        artifact_errors() +
        artifact_errors(BUILD_TOOLS_ARTIFACTS, BUILD_TOOLS_ARCHIVE_PREFIX, True, BUILD_TOOLS_ARCHIVE_SEPARATOR) +
        artifact_errors(PLATFORM_ARTIFACTS, "", False) +
        artifact_errors(PLATFORM_TOOLS_ARTIFACTS, PLATFORM_TOOLS_ARCHIVE_PREFIX) +
        artifact_errors(EMULATOR_ARTIFACTS, "")
    )
    if len(errors) > 0:
        fail("android: " + "; ".join(errors))
    http_file(
        name = BUNDLETOOL_REPOSITORY,
        canonical_id = canonical_id_for(bundletool_url(), "bundletool"),
        downloaded_file_path = "bundletool-all.jar",
        sha256 = BUNDLETOOL_SHA256,
        urls = [bundletool_url()],
    )
    root_requests = []
    other_requests = []
    accepted = accepted_ids(module_ctx)
    for module in module_ctx.modules:
        for tag in module.tags.configure:
            (root_requests if module.is_root else other_requests).append(_configure_tag(tag, accepted))
    selected = select_request(root_requests, other_requests, _configure_tag(default_request(), accepted))
    if selected.error != "":
        fail(selected.error)
    request = selected.request
    license_error = "; ".join(license_errors(request))
    request = _configure_tag(request, default_request().accept_licenses)
    failures = request_errors(request)
    if len(failures) > 0:
        fail("android: " + "; ".join(failures))
    repos = package_repositories(request)
    if request.enabled:
        mirror = request.mirror if request.mirror != "" else DEFAULT_MIRROR
        for host in sorted({SDK_HOSTS[cell]: True for cell in repos["ndk"].keys()}.keys()):
            _declare(android_ndk_repo, ndk_repository_name(host), NDK_ARTIFACTS[host], "ndk", mirror, license_error, exe_suffix = NDK_TOOL_SUFFIX[host], host = host, prebuilt = NDK_PREBUILT[host])
        for host in sorted({SDK_HOSTS[cell]: True for cell in repos["build_tools"].keys()}.keys()):
            _declare(android_build_tools_repo, build_tools_repository_name(host), BUILD_TOOLS_ARTIFACTS[host], "build-tools", mirror, license_error, exe_suffix = NDK_TOOL_SUFFIX[host], host = host)
        for level in sorted(repos["platform"].keys()):
            _declare(android_platform_repo, repos["platform"][level], PLATFORM_ARTIFACTS[level], "platform", mirror, license_error)
        for host in sorted({SDK_HOSTS[cell]: True for cell in repos.get("platform_tools", {}).keys()}.keys()):
            _declare(android_platform_tools_repo, platform_tools_repository_name(host), PLATFORM_TOOLS_ARTIFACTS[host], "platform-tools", mirror, license_error, exe_suffix = NDK_TOOL_SUFFIX[host], host = host)
        for host in sorted(repos.get("emulator", {}).keys()):
            _declare(android_emulator_repo, repos["emulator"][host], EMULATOR_ARTIFACTS[host], "emulator", mirror, license_error, exe_suffix = NDK_TOOL_SUFFIX[host], host = host)
    _declare_app_sdk(request, license_error)
    platform_repos = repos.get("platform", {})
    hub_repo(
        name = HUB_NAME,
        files = {"BUILD.bazel": hub_build(
            repos.get("ndk", {}),
            repos.get("build_tools", {}),
            BUNDLETOOL_REPOSITORY,
            platform_repo = platform_repos[sorted(platform_repos.keys())[0]] if len(platform_repos) > 0 else "",
            platform_tools_repos = repos.get("platform_tools", {}),
            emulator_repos = repos.get("emulator", {}),
        )},
    )
    return module_ctx.extension_metadata(reproducible = True)

android = module_extension(
    implementation = _android_impl,
    tag_classes = {
        "configure": tag_class(attrs = {
            "api_level": attr.int(
                doc = "Platform API level to configure, zero for the default.",
                default = 0,
            ),
            "enabled": attr.bool(
                doc = "Whether to download the configured SDK packages.",
                default = True,
            ),
            "extra_packages": attr.string_list(
                doc = "Extra SDK packages to fetch, such as platform-tools or emulator.",
                default = [],
            ),
            "mirror": attr.string(
                doc = "Https base URL that SDK archives are downloaded from.",
                default = "",
            ),
        }),
    },
)
