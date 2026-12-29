"""macOS applications over Rust static libraries, checked and shipped ad hoc signed."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("@rules_apple//apple:macos.bzl", "macos_application")
load("@rules_apple//apple:providers.bzl", "AppleBinaryInfo", "AppleBundleInfo")
load("@rules_apple//apple:versioning.bzl", "apple_bundle_version")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//apple/private/bundle:checks.bzl", "APPLE_CHECKS")
load("//apple/private/bundle:defs.bzl", "NO_PATH", "XCODE_CHECK_ATTRS", "app_objc_library", "app_transition", "cell_providers", "check_cell", "checked_sdk", "display", "flat_resources", "info_plist", "label_text", "library_archives", "platform_names", "resolved_xcode")
load("//apple/private/bundle:validate.bzl", "require_min_os_version")
load("//apple/private/ios:cell.bzl", "APPLE_BUILD_HOST")
load("//cc/private/quality:checks.bzl", "CC_AND_OBJC_SOURCE_SPECS")
load("//cli/launcher:defs.bzl", "RUNTIME_LAUNCHER_ATTRS", "runtime_launcher")
load("//core:entry.bzl", "dx_require_plain_list")
load("//core:platform.bzl", "PLATFORMS_ATTRS", "platform_identity", "platform_labels", "single_platform_attrs")
load("//core:platform_key.bzl", "arch_name")
load("//core:resources.bzl", "dx_heavy_resources")
load("//core:rlocation.bzl", "repo_relative_path", "rlocation_path")
load("//core:wrapper.bzl", "dx_declare_checked", "dx_quality_sources", "dx_with_validations")
load("//core/modules:platforms.bzl", "PLATFORMS")
load("//platforms/private:target.bzl", "platforms_kwargs")
load(":validate.bzl", "MACOS_COMPATIBLE_WITH", "MACOS_SELECTION_COMPATIBLE_WITH", "macos_app_errors", "macos_target")

visibility(["//apple", "//apple/tests"])

_PLATFORM = "macos_arm64"

_ARCH = PLATFORMS[_PLATFORM]["cpu"]

def _macho_arch(ctx):
    """Returns the Mach-O arch name of the platform, or "" when it is not a macOS platform."""
    identity = platform_identity(ctx)
    if identity.os != "macos":
        return ""
    return arch_name(identity.cpu)

def _macos_selection_impl(ctx):
    failures = macos_app_errors(struct(
        arch = _macho_arch(ctx),
        bundle_id = ctx.attr.bundle_id,
        entitlements = ctx.attr.entitlements,
        entry = ctx.attr.entry,
        frameworks = list(ctx.attr.framework_imports),
        library = ctx.attr.library,
        min_os = ctx.attr.min_os,
        plugins = list(ctx.attr.plugins),
        provisioning_profile = ctx.attr.provisioning_profile,
        resources = list(ctx.attr.resources),
        srcs = list(ctx.attr.srcs),
        version = ctx.attr.version,
    ))
    if len(failures) > 0:
        fail("; ".join(failures))
    return [CcInfo()]

_macos_selection = rule(
    implementation = _macos_selection_impl,
    doc = "Fails analysis when a macOS app declaration is invalid.",
    attrs = {
        "bundle_id": attr.string(doc = "Reverse DNS bundle identifier of the app.", mandatory = True),
        "entitlements": attr.string(doc = "Entitlements label text, which building rejects.", mandatory = True),
        "entry": attr.string(doc = "Label text of the Swift @main module of the app.", mandatory = True),
        "framework_imports": attr.string_list(doc = "Label texts of embedded frameworks.", mandatory = True),
        "library": attr.string(doc = "Label text of the Rust library the app links.", mandatory = True),
        "min_os": attr.string_dict(doc = "Oldest macOS version the app runs on, such as {\"macos\": \"15.0\"}. Empty means the floor.", mandatory = True),
        "plugins": attr.string_list(doc = "Label texts of plugins placed under PlugIns.", mandatory = True),
        "provisioning_profile": attr.string(doc = "Provisioning profile label text, which building rejects.", mandatory = True),
        "resources": attr.string_list(doc = "Label texts of resource files bundled into the app.", mandatory = True),
        "srcs": attr.string_list(doc = "Label texts of native sources, including the entry point.", mandatory = True),
        "version": attr.string(doc = "Bundle version string of the app.", mandatory = True),
    } | single_platform_attrs("apple_macos_app"),
)

def _macos_cell_impl(ctx):
    xcode_config, xcode = resolved_xcode(ctx, "apple_macos_app", "app")
    inputs = []
    cc_infos = []
    if ctx.attr.library != None:
        inputs.extend(library_archives("apple_macos_app", ctx.attr.library))
        cc_infos.append(ctx.attr.library[CcInfo])
    report = check_cell(
        ctx,
        "apple_macos_app",
        _PLATFORM,
        "macosx",
        "1",
        _ARCH,
        apple_common.platform.macos,
        apple_common.platform_type.macos,
        "AppleMacosLibraryCell",
        xcode_config,
        xcode,
        inputs,
    )
    return cell_providers(ctx, cc_infos, report)

_macos_cell = rule(
    implementation = _macos_cell_impl,
    doc = "Checks and forwards the app library for macos_arm64.",
    attrs = XCODE_CHECK_ATTRS | {
        "library": attr.label(
            doc = "Rust static library target linked into the app.",
            providers = [CcInfo],
        ),
    },
    fragments = ["apple"],
)

def _lines(names):
    return "\n".join(names)

def owner_relative_path(short_path, package):
    """Returns a file path relative to its owning package, as rules_apple places it."""
    path = repo_relative_path(short_path)
    if package and path.startswith(package + "/"):
        path = path[len(package) + 1:]
    return path

def _framework_names(frameworks):
    return [framework[AppleBundleInfo].bundle_name for framework in frameworks]

def _plugin_names(plugins):
    names = []
    for plugin in plugins:
        found = []
        if AppleBundleInfo in plugin:
            info = plugin[AppleBundleInfo]
            found.append(info.bundle_name + info.bundle_extension)
        elif AppleBinaryInfo in plugin:
            found.append(plugin[AppleBinaryInfo].binary.basename)
        else:
            for file in plugin.files.to_list():
                found.append(owner_relative_path(file.short_path, file.owner.package if file.owner else plugin.label.package))
        if not found:
            fail("apple_macos_app: plugin '{}' places nothing under PlugIns".format(display(plugin.label)))
        names.extend(found)
    return sorted(names)

def _macos_app_check_impl(ctx):
    bundle = ctx.attr.app
    info = bundle[AppleBundleInfo]
    if info.archive.is_directory:
        fail("apple_macos_app: '{}' built a bundle directory; want a zipped .app".format(display(bundle.label)))
    xcode_config, xcode = resolved_xcode(ctx, "apple_macos_app", "app")
    min_os = ctx.attr.min_os["macos"]
    sdk_version = checked_sdk("apple_macos_app", "macos", min_os, xcode_config, apple_common.platform.macos)
    identity = ctx.actions.declare_file(ctx.label.name + ".app.identity.json")
    zipped = ctx.actions.declare_file(ctx.label.name + ".zip")
    args = ctx.actions.args()
    args.add("apple_ops")
    args.add("macos-app-check")
    args.add(identity)
    args.add(zipped)
    args.add(info.archive)
    args.add_all([
        info.bundle_name,
        info.bundle_extension,
        info.executable_name,
        info.bundle_id,
        ctx.attr.version,
        min_os,
        _ARCH,
        xcode,
        sdk_version,
        _lines(_framework_names(ctx.attr.frameworks)),
        _lines(_plugin_names(ctx.attr.plugins)),
        _lines(flat_resources(ctx.files.resources)),
    ])
    env = {"PATH": NO_PATH}
    env.update(apple_common.apple_host_system_env(xcode_config))
    ctx.actions.run(
        executable = ctx.executable._dx,
        arguments = [args],
        inputs = [info.archive],
        outputs = [identity, zipped],
        env = env,
        execution_requirements = xcode_config.execution_info(),
        mnemonic = "AppleMacosAppCheck",
        resource_set = dx_heavy_resources,
        progress_message = "Checking the macOS app bundle of %{label}",
    )
    return [
        runtime_launcher(
            ctx,
            "apple_ops",
            ["arg=run-macos-app", "path=" + rlocation_path(ctx, zipped)],
            runfiles = [ctx.runfiles(files = [zipped])],
            files = depset([zipped, identity]),
        ),
        info,
        dx_with_validations(bundle[OutputGroupInfo] if OutputGroupInfo in bundle else None, [identity]),
        dx_quality_sources(ctx.files.srcs + ctx.files.hdrs, CC_AND_OBJC_SOURCE_SPECS, str(ctx.label)),
    ]

macos_app_transition = app_transition("macos", "//command_line_option:macos_cpus", lambda _attr: [_ARCH])

_macos_app_check = rule(
    implementation = _macos_app_check_impl,
    doc = "Checks one upstream macOS application bundle and forwards it with its identity.",
    cfg = macos_app_transition,
    attrs = XCODE_CHECK_ATTRS | {
        "app": attr.label(
            doc = "The upstream macos_application.",
            mandatory = True,
            providers = [AppleBundleInfo],
        ),
        "frameworks": attr.label_list(
            doc = "Frameworks the bundle must embed under Frameworks.",
            providers = [AppleBundleInfo],
        ),
        "hdrs": attr.label_list(doc = "Headers of the app entry point.", allow_files = True),
        "plugins": attr.label_list(doc = "Plugins the bundle must hold under PlugIns.", allow_files = True),
        "resources": attr.label_list(doc = "Resource files the bundle must hold.", allow_files = True),
        "srcs": attr.label_list(doc = "Sources of the app entry point.", allow_files = True),
        "upstream": attr.label(
            doc = "The objc_library of the app entry point.",
            mandatory = True,
            providers = [CcInfo],
        ),
        "version": attr.string(doc = "Bundle version string of the app.", mandatory = True),
    } | PLATFORMS_ATTRS | RUNTIME_LAUNCHER_ATTRS,
    executable = True,
    fragments = ["apple"],
)

def apple_macos_app(
        name,
        srcs = None,
        hdrs = [],
        deps = None,
        entry = None,
        library = None,
        frameworks = [],
        plugins = [],
        resources = [],
        infoplists = [],
        bundle_id = "",
        version = "",
        min_os = {},
        platforms = [],
        entitlements = None,
        provisioning_profile = None,
        tags = None,
        testonly = None,
        visibility = None):
    """Builds one upstream macOS application over a Rust library, checked and ad hoc signed."""
    dx_require_plain_list("apple_macos_app", name, "frameworks", frameworks)
    dx_require_plain_list("apple_macos_app", name, "plugins", plugins)
    dx_require_plain_list("apple_macos_app", name, "resources", resources)
    dx_require_plain_list("apple_macos_app", name, "srcs", srcs)
    srcs = srcs or []
    deps = deps or []
    tags = tags or []
    macos_version = require_min_os_version("apple_macos_app", name, "macos", min_os)
    _macos_selection(
        name = name + "_selection",
        platforms = [str(label) for label in platform_labels(platforms)],
        bundle_id = bundle_id,
        entitlements = label_text(entitlements),
        entry = label_text(entry),
        framework_imports = [label_text(framework) for framework in frameworks],
        library = label_text(library),
        min_os = min_os,
        plugins = [label_text(plugin) for plugin in plugins],
        provisioning_profile = label_text(provisioning_profile),
        resources = [label_text(resource) for resource in resources],
        srcs = [label_text(src) for src in srcs],
        version = version,
        tags = ["manual"],
        target_compatible_with = MACOS_SELECTION_COMPATIBLE_WITH,
        testonly = testonly,
        visibility = ["//visibility:private"],
    )
    entry_deps = [":" + name + "_selection"]
    if entry != None:
        entry_deps.append(entry)
    if library != None:
        _macos_cell(
            name = name + "_library",
            library = library,
            tags = ["manual"],
            testonly = testonly,
            target_compatible_with = MACOS_COMPATIBLE_WITH,
            visibility = ["//visibility:private"],
        )
        entry_deps.append(":" + name + "_library")
    app_objc_library(
        name = name + "_entry",
        srcs = srcs,
        hdrs = hdrs,
        deps = entry_deps + deps,
        testonly = testonly,
        target_compatible_with = MACOS_COMPATIBLE_WITH,
    )
    apple_bundle_version(
        name = name + "_version",
        build_version = version,
        short_version_string = version,
        tags = ["manual"],
        testonly = testonly,
        visibility = ["//visibility:private"],
    )
    if len(infoplists) == 0:
        write_file(
            name = name + "_infoplist",
            out = name + "_Info.plist",
            content = [info_plist("APPL")],
            testonly = testonly,
            visibility = ["//visibility:private"],
        )
        infoplists = [":" + name + "_infoplist"]
    macos_application(
        name = name + "_bundle",
        additional_contents = {plugin: "PlugIns" for plugin in plugins},
        bundle_id = bundle_id,
        bundle_name = name,
        frameworks = frameworks,
        infoplists = infoplists,
        minimum_os_version = macos_version,
        resources = resources,
        version = ":" + name + "_version",
        deps = [":" + name + "_entry"],
        tags = ["manual"],
        testonly = testonly,
        target_compatible_with = MACOS_COMPATIBLE_WITH,
        visibility = ["//visibility:private"],
    )
    dx_declare_checked(
        _macos_app_check,
        name = name,
        checks = APPLE_CHECKS,
        app = ":" + name + "_bundle",
        frameworks = frameworks,
        hdrs = hdrs,
        min_os = {"macos": macos_version},
        plugins = plugins,
        resources = resources,
        srcs = srcs,
        upstream = ":" + name + "_entry",
        version = version,
        tags = tags,
        testonly = testonly,
        target_compatible_with = MACOS_COMPATIBLE_WITH + APPLE_BUILD_HOST,
        visibility = visibility,
        **platforms_kwargs(macos_target(platform_names(platforms))),
    )
