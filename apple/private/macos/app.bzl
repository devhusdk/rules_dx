"""macOS applications over Rust static libraries, checked and shipped ad hoc signed."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("@rules_apple//apple:macos.bzl", "macos_application")
load("@rules_apple//apple:providers.bzl", "AppleBinaryInfo", "AppleBundleInfo")
load("@rules_apple//apple:versioning.bzl", "apple_bundle_version")
load("@rules_cc//cc:objc_library.bzl", "objc_library")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//apple/private/bundle:defs.bzl", "EXTRA_TOOLCHAINS_SETTING", "NO_PATH", "SIGNING_CERTIFICATE", "apple_extra_toolchains", "archives", "check_cell", "display", "flat_resources", "label_text", "resolved_xcode")
load("//apple/private/bundle:pins.bzl", "MACOS_DEPLOYMENT", "XCODE_VERSION")
load("//apple/private/xcode:license.bzl", "XCODE_LICENSE_ATTR")
load("//cli/launcher:defs.bzl", "NATIVE_LAUNCHER_ATTRS", "write_native_launcher")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:platform.bzl", "platform_identity", "single_platform_attrs")
load("//core:platform_key.bzl", "macos_os_attr", "target_is_macos")
load("//core:resources.bzl", "dx_heavy_resources")
load("//core:rlocation.bzl", "repo_relative_path", "rlocation_path")
load("//core:wrapper.bzl", "dx_quality_sources")
load("//core/quality:sources.bzl", "UPSTREAM_CC_CLASS_EXTENSIONS")
load(":validate.bzl", "MACOS_COMPATIBLE_WITH", "MACOS_SELECTION_COMPATIBLE_WITH", "macos_app_errors")

_CELL = "macos/arm64"

_QUALITY_SPECS = [(k, UPSTREAM_CC_CLASS_EXTENSIONS[k]) for k in ("c", "cpp", "objc", "objcpp")]

_INFO_PLIST = """<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleExecutable</key>
  <string>$(EXECUTABLE_NAME)</string>
  <key>CFBundleIdentifier</key>
  <string>$(PRODUCT_BUNDLE_IDENTIFIER)</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>$(PRODUCT_NAME)</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
</dict>
</plist>
"""

def _macho_arch(ctx):
    """Returns the Mach-O arch name of the platform, or "" when it is not a macOS platform."""
    identity = platform_identity(ctx)
    if identity.os != "macos":
        return ""
    return {"aarch64": "arm64", "x86_64": "x86_64"}.get(identity.cpu, "")

def _macos_selection_impl(ctx):
    failures = macos_app_errors(struct(
        arch = _macho_arch(ctx),
        bundle_id = ctx.attr.bundle_id,
        deployment = ctx.attr.deployment,
        entitlements = ctx.attr.entitlements,
        entry = ctx.attr.entry,
        frameworks = list(ctx.attr.framework_imports),
        library = ctx.attr.library,
        plugins = list(ctx.attr.plugins),
        provisioning_profile = ctx.attr.provisioning_profile,
        resources = list(ctx.attr.resources),
        srcs = list(ctx.attr.srcs),
        version = ctx.attr.version,
        xcode_version = ctx.attr.xcode_version,
    ))
    if len(failures) > 0:
        fail("; ".join(failures))
    return [CcInfo()]

_macos_selection = rule(
    implementation = _macos_selection_impl,
    doc = "Fails analysis when a macOS app declaration is invalid.",
    attrs = {
        "bundle_id": attr.string(doc = "Reverse DNS bundle identifier of the app.", mandatory = True),
        "deployment": attr.string(doc = "Minimum macOS version the app supports.", mandatory = True),
        "entitlements": attr.string(doc = "Entitlements label text, which building rejects.", mandatory = True),
        "entry": attr.string(doc = "Label text of the Swift @main module of the app.", mandatory = True),
        "framework_imports": attr.string_list(doc = "Label texts of embedded frameworks.", mandatory = True),
        "library": attr.string(doc = "Label text of the Rust library the app links.", mandatory = True),
        "plugins": attr.string_list(doc = "Label texts of plugins placed under PlugIns.", mandatory = True),
        "provisioning_profile": attr.string(doc = "Provisioning profile label text, which building rejects.", mandatory = True),
        "resources": attr.string_list(doc = "Label texts of resource files bundled into the app.", mandatory = True),
        "srcs": attr.string_list(doc = "Label texts of native sources, including the entry point.", mandatory = True),
        "version": attr.string(doc = "Bundle version string of the app.", mandatory = True),
        "xcode_version": attr.string(doc = "Xcode version the app build is pinned to.", mandatory = True),
    } | single_platform_attrs("apple_macos_app"),
)

def _has(ctx, constraint):
    return ctx.target_platform_has_constraint(constraint[platform_common.ConstraintValueInfo])

def _target_cell(ctx):
    if not target_is_macos(ctx):
        return ""
    if _has(ctx, ctx.attr._arm64):
        return "macos/arm64"
    if _has(ctx, ctx.attr._x86_64):
        return "macos/x86_64"
    return "macos/unknown"

def _macos_cell_impl(ctx):
    got = _target_cell(ctx)
    if got == "":
        fail("apple_macos_app: library cell {} builds for no macOS platform here; build the app target so rules_apple selects the cell".format(_CELL))
    if got != _CELL:
        fail("apple_macos_app: app declares {} but this build targets {}; build the app target, which selects its cell".format(_CELL, got))
    xcode_config, xcode = resolved_xcode(ctx, "apple_macos_app", "app")
    inputs = []
    cc_infos = []
    if ctx.attr.library != None:
        cc_info = ctx.attr.library[CcInfo]
        found = archives(cc_info)
        if len(found) == 0:
            fail("apple_macos_app: library {} links no static archive; pass a Rust static library".format(display(ctx.attr.library.label)))
        inputs.extend(found)
        cc_infos.append(cc_info)
    report = check_cell(
        ctx,
        "apple_macos_app",
        _CELL,
        "macosx",
        "1",
        apple_common.platform.macos,
        apple_common.platform_type.macos,
        "AppleMacosLibraryCell",
        xcode_config,
        xcode,
        inputs,
    )
    checked = CcInfo(linking_context = cc_common.create_linking_context(
        linker_inputs = depset([cc_common.create_linker_input(
            owner = ctx.label,
            additional_inputs = depset([report]),
        )]),
    ))
    return [
        cc_common.merge_cc_infos(cc_infos = cc_infos + [checked]),
        DefaultInfo(files = depset([report])),
    ]

_macos_cell = rule(
    implementation = _macos_cell_impl,
    doc = "Checks and forwards the app library for the macOS arm64 cell.",
    attrs = {
        "library": attr.label(
            doc = "Rust static library target linked into the app.",
            providers = [CcInfo],
        ),
        "xcode_version": attr.string(
            doc = "Xcode version the build must belong to, or empty to skip the check.",
            default = "",
        ),
        "_arm64": attr.label(default = "@platforms//cpu:aarch64"),
        "_dx": attr.label(
            default = Label("@dx_prebuilt//dx:apple_ops"),
            cfg = "exec",
            executable = True,
            doc = "dx, whose apple_ops subcommand runs the check.",
        ),
        "_macos": macos_os_attr(),
        "_x86_64": attr.label(default = "@platforms//cpu:x86_64"),
        "_xcode_config": attr.label(
            default = configuration_field(
                name = "xcode_config_label",
                fragment = "apple",
            ),
        ),
        "_xcode_license": XCODE_LICENSE_ATTR,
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
    bundle = ctx.attr.app[0]
    info = bundle[AppleBundleInfo]
    if info.archive.is_directory:
        fail("apple_macos_app: '{}' built a bundle directory; want a zipped .app".format(display(bundle.label)))
    xcode_config, xcode = resolved_xcode(ctx, "apple_macos_app", "app")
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
        ctx.attr.deployment,
        _macho_arch(ctx),
        xcode,
        str(xcode_config.sdk_version_for_platform(apple_common.platform.macos)),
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
    launcher, _, launcher_runfiles = write_native_launcher(ctx, "\n".join([
        "program=" + rlocation_path(ctx, ctx.executable._runtime),
        "env=DX_RUNTIME_TOOL\tapple_ops",
        "arg=run-macos-app",
        "path=" + rlocation_path(ctx, zipped),
    ]) + "\n")
    groups = {}
    validation = [identity]
    if OutputGroupInfo in bundle:
        for group in dir(bundle[OutputGroupInfo]):
            groups[group] = getattr(bundle[OutputGroupInfo], group)
        if "_validation" in groups:
            validation = depset([identity], transitive = [groups["_validation"]])
    groups["_validation"] = validation
    return [
        DefaultInfo(
            files = depset([zipped, identity]),
            executable = launcher,
            runfiles = launcher_runfiles.merge_all([
                ctx.runfiles(files = [zipped]),
                ctx.attr._runtime[0][DefaultInfo].default_runfiles,
            ]),
        ),
        info,
        OutputGroupInfo(**groups),
        dx_quality_sources(ctx.files.srcs + ctx.files.hdrs, _QUALITY_SPECS, str(ctx.label)),
    ]

_MACOS_CPUS = "//command_line_option:macos_cpus"

_MACOS_MINIMUM_OS = "//command_line_option:macos_minimum_os"

_XCODE_VERSION_SETTING = "//command_line_option:xcode_version"

def _macos_cell_transition_impl(settings, attr):
    return {
        EXTRA_TOOLCHAINS_SETTING: apple_extra_toolchains(settings[EXTRA_TOOLCHAINS_SETTING]),
        SIGNING_CERTIFICATE: "-",
        _MACOS_CPUS: ["arm64"],
        _MACOS_MINIMUM_OS: attr.deployment,
        _XCODE_VERSION_SETTING: attr.xcode_version,
    }

_macos_cell_transition = transition(
    implementation = _macos_cell_transition_impl,
    inputs = [EXTRA_TOOLCHAINS_SETTING],
    outputs = [EXTRA_TOOLCHAINS_SETTING, SIGNING_CERTIFICATE, _MACOS_CPUS, _MACOS_MINIMUM_OS, _XCODE_VERSION_SETTING],
)

_macos_app_check = rule(
    implementation = _macos_app_check_impl,
    doc = "Checks one upstream macOS application bundle and forwards it with its identity.",
    attrs = {
        "app": attr.label(
            doc = "The upstream macos_application, built ad hoc signed for macos/arm64.",
            cfg = _macos_cell_transition,
            mandatory = True,
            providers = [AppleBundleInfo],
        ),
        "deployment": attr.string(doc = "Minimum macOS version the app supports.", mandatory = True),
        "frameworks": attr.label_list(
            doc = "Frameworks the bundle must embed under Frameworks.",
            providers = [AppleBundleInfo],
        ),
        "hdrs": attr.label_list(doc = "Headers of the app entry point.", allow_files = True),
        "plugins": attr.label_list(doc = "Plugins the bundle must hold under PlugIns.", allow_files = True),
        "resources": attr.label_list(doc = "Resource files the bundle must hold.", allow_files = True),
        "srcs": attr.label_list(doc = "Sources of the app entry point.", allow_files = True),
        "upstream": attr.label(
            doc = "The app entry point objc_library, compiled for macos/arm64.",
            cfg = _macos_cell_transition,
            mandatory = True,
            providers = [CcInfo],
        ),
        "version": attr.string(doc = "Bundle version string of the app.", mandatory = True),
        "xcode_version": attr.string(doc = "Xcode version the app build is pinned to.", mandatory = True),
        "_dx": attr.label(
            default = Label("@dx_prebuilt//dx:apple_ops"),
            cfg = "exec",
            executable = True,
            doc = "dx, whose apple_ops subcommand runs the check.",
        ),
        "_runtime": attr.label(
            default = Label("@dx_prebuilt//:runtime"),
            executable = True,
            cfg = no_coverage_transition,
            doc = "dx-runtime, whose apple_ops helper runs the operation.",
        ),
        "_xcode_config": attr.label(
            default = configuration_field(
                name = "xcode_config_label",
                fragment = "apple",
            ),
        ),
        "_xcode_license": XCODE_LICENSE_ATTR,
    } | single_platform_attrs("apple_macos_app") | NATIVE_LAUNCHER_ATTRS,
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
        deployment = "",
        platforms = [],
        xcode_version = "",
        entitlements = None,
        provisioning_profile = None,
        tags = None,
        testonly = None,
        visibility = None):
    """Builds one upstream macOS application over a Rust library, checked and ad hoc signed."""
    deployment = deployment or MACOS_DEPLOYMENT
    xcode_version = xcode_version or XCODE_VERSION
    srcs = srcs or []
    deps = deps or []
    tags = tags or []
    platforms = [str(native.package_relative_label(platform)) for platform in platforms]
    _macos_selection(
        name = name + "_selection",
        platforms = platforms,
        bundle_id = bundle_id,
        deployment = deployment,
        entitlements = label_text(entitlements),
        entry = label_text(entry),
        framework_imports = [label_text(framework) for framework in frameworks],
        library = label_text(library),
        plugins = [label_text(plugin) for plugin in plugins],
        provisioning_profile = label_text(provisioning_profile),
        resources = [label_text(resource) for resource in resources],
        srcs = [label_text(src) for src in srcs],
        version = version,
        xcode_version = xcode_version,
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
            xcode_version = xcode_version,
            tags = ["manual"],
            testonly = testonly,
            target_compatible_with = MACOS_COMPATIBLE_WITH,
            visibility = ["//visibility:private"],
        )
        entry_deps.append(":" + name + "_library")
    objc_library(
        name = name + "_entry",
        srcs = srcs,
        hdrs = hdrs,
        deps = entry_deps + deps,
        tags = ["manual"],
        testonly = testonly,
        target_compatible_with = MACOS_COMPATIBLE_WITH,
        visibility = ["//visibility:private"],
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
            content = [_INFO_PLIST],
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
        minimum_os_version = deployment,
        resources = resources,
        version = ":" + name + "_version",
        deps = [":" + name + "_entry"],
        tags = ["manual"],
        testonly = testonly,
        target_compatible_with = MACOS_COMPATIBLE_WITH,
        visibility = ["//visibility:private"],
    )
    _macos_app_check(
        name = name,
        app = ":" + name + "_bundle",
        platforms = platforms,
        deployment = deployment,
        frameworks = frameworks,
        hdrs = hdrs,
        plugins = plugins,
        resources = resources,
        srcs = srcs,
        upstream = ":" + name + "_entry",
        version = version,
        xcode_version = xcode_version,
        tags = tags,
        testonly = testonly,
        target_compatible_with = MACOS_COMPATIBLE_WITH,
        visibility = visibility,
    )
