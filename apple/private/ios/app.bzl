"""Simulator and device applications and XCFrameworks over Rust static libraries."""

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("@rules_apple//apple:apple.bzl", "apple_xcframework")
load("@rules_apple//apple:ios.bzl", "ios_application", "ios_unit_test")
load("@rules_apple//apple:providers.bzl", "AppleBundleInfo", "AppleDeviceTestRunnerInfo", "AppleTestRunnerInfo", "apple_provider")
load("@rules_apple//apple:versioning.bzl", "apple_bundle_version")
load("@rules_apple//apple/testing/default_runner:ios_xctestrun_runner.bzl", "ios_xctestrun_runner")
load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//apple/private/bundle:checks.bzl", "APPLE_CHECKS")
load("//apple/private/bundle:defs.bzl", "NO_PATH", "XCODE_CHECK_ATTRS", "app_objc_library", "cell_providers", "check_cell", "display", "flat_resources", "framework_binaries", "info_plist", "label_text", "library_archives", "platform_names", "resolved_xcode")
load("//apple/private/bundle:validate.bzl", "min_os_version", "require_min_os_version")
load("//apple/private/xcode:version.bzl", "xcode_transition")
load("//cc/private/quality:checks.bzl", "CC_AND_OBJC_SOURCE_SPECS")
load("//core:entry.bzl", "dx_require_plain_list")
load("//core:fuzz_bench.bzl", "dx_public_tags")
load("//core:no_coverage.bzl", "no_coverage_transition")
load("//core:platform.bzl", "PLATFORMS_ATTRS")
load("//core:resources.bzl", "dx_heavy_resources", "dx_test_requirements", "dx_test_resources", "dx_without_resource_tags")
load("//core:wrapper.bzl", "dx_declare_checked", "dx_quality_sources", "dx_test_resources_attr")
load("//platforms/private:target.bzl", "platforms_kwargs")
load(":app_validate.bzl", "ios_app_errors", "ios_test_coverage_kwargs", "ios_test_errors", "ios_test_source_errors", "ios_xcframework_errors", "ios_xcframework_header_name_errors")
load(":cell.bzl", "APPLE_BUILD_HOST", "TARGET_PLATFORM", "ios_platform", "simulator_app_providers", "simulator_app_rule")
load(":defs.bzl", "ios_app_transition")
load(":simulator.bzl", "test_simulator")
load(":validate.bzl", "IOS_PLATFORMS", "ios_platform_errors")

visibility(["//apple", "//apple/tests"])

_INFO_PLIST = info_plist("APPL", """  <key>LSRequiresIPhoneOS</key>
  <true/>
  <key>UILaunchScreen</key>
  <dict/>
""")

def _app_selection_impl(ctx):
    selected = ios_platform_errors("apple_ios_app", ctx.attr.platforms)
    if len(selected) > 0:
        fail("; ".join(selected))
    failures = ios_app_errors(struct(
        bundle_id = ctx.attr.bundle_id,
        entitlements = ctx.attr.entitlements,
        entry = ctx.attr.entry,
        frameworks = list(ctx.attr.framework_imports),
        library = ctx.attr.library,
        min_os = ctx.attr.min_os,
        platform = ctx.attr.platforms[0],
        provisioning_profile = ctx.attr.provisioning_profile,
        resources = list(ctx.attr.resources),
        srcs = list(ctx.attr.srcs),
        version = ctx.attr.version,
    ))
    if len(failures) > 0:
        fail("; ".join(failures))
    return [CcInfo()]

_app_selection = rule(
    implementation = _app_selection_impl,
    doc = "Fails analysis when an iOS app declaration is invalid.",
    attrs = {
        "bundle_id": attr.string(
            doc = "Reverse DNS bundle identifier of the app.",
            mandatory = True,
        ),
        "entitlements": attr.string(
            doc = "Path of the entitlements file, or empty for none.",
            mandatory = True,
        ),
        "entry": attr.string(
            doc = "Label text of the Swift @main module, or empty.",
            mandatory = True,
        ),
        "framework_imports": attr.string_list(
            doc = "Label texts of XCFramework imports linked into the app.",
            mandatory = True,
        ),
        "library": attr.string(
            doc = "Label text of the Rust library the app links.",
            mandatory = True,
        ),
        "min_os": attr.string_dict(
            doc = "Oldest iOS version the app runs on, such as {\"ios\": \"18.0\"}. Empty means the floor.",
            mandatory = True,
        ),
        "platforms": attr.string_list(
            doc = "Names of the platforms attr, or label texts of platforms without a name.",
            mandatory = True,
        ),
        "provisioning_profile": attr.string(
            doc = "Path of the provisioning profile used for device builds.",
            mandatory = True,
        ),
        "resources": attr.string_list(
            doc = "Label texts of resource files bundled into the app.",
            mandatory = True,
        ),
        "srcs": attr.string_list(
            doc = "Label texts of native sources, including the UIApplicationMain entry point.",
            mandatory = True,
        ),
        "version": attr.string(doc = "Bundle version string of the app.", mandatory = True),
    },
)

def _library_cell_impl(ctx):
    errors = ios_platform_errors("apple_ios_app", ctx.attr.platforms)
    if len(errors) > 0:
        fail("; ".join(errors))
    want = ctx.attr.platforms[0]
    got = ctx.attr.target
    if got == "":
        fail("apple_ios_app: library {} builds for no iOS platform here; build the app target, which selects its platform".format(want))
    if got != want:
        fail("apple_ios_app: app declares {} but this build targets {}; build the app target, which selects its platform".format(want, got))
    platform = IOS_PLATFORMS[want]
    library = ctx.attr.library[0] if ctx.attr.library else None
    xcode_config, xcode = resolved_xcode(ctx, "apple_ios_app", "app")
    inputs = []
    cc_infos = []
    if library != None:
        inputs.extend(library_archives("apple_ios_app", library))
        cc_infos.append(library[CcInfo])
    for framework in ctx.attr.frameworks:
        binaries = framework_binaries(framework[CcInfo])
        if len(binaries) == 0:
            fail("apple_ios_app: framework {} links no framework binary; pass an apple_dynamic_xcframework_import".format(display(framework.label)))
        inputs.extend(binaries)
    report = check_cell(
        ctx,
        "apple_ios_app",
        want,
        platform.sdk,
        platform.mach_o_platform,
        platform.arch,
        ios_platform(platform),
        apple_common.platform_type.ios,
        "AppleIosLibraryCell",
        xcode_config,
        xcode,
        inputs,
    )
    return cell_providers(ctx, cc_infos, report)

_library_cell = rule(
    implementation = _library_cell_impl,
    doc = "Checks and forwards the app library for one iOS platform.",
    attrs = XCODE_CHECK_ATTRS | {
        "frameworks": attr.label_list(
            doc = "XCFramework import targets whose binaries are linked into the app.",
            providers = [CcInfo],
        ),
        "library": attr.label(
            doc = "Rust static library target linked into the app.",
            cfg = no_coverage_transition,
            providers = [CcInfo],
        ),
        "platforms": attr.string_list(
            doc = "The one iOS platform the app declares.",
            mandatory = True,
        ),
        "target": attr.string(
            doc = "The iOS platform this build targets, or empty for another OS.",
            mandatory = True,
        ),
    },
    fragments = ["apple"],
)

def _forced(ctx, cc_info):
    inputs = []
    for linker_input in cc_info.linking_context.linker_inputs.to_list():
        libraries = []
        for library in linker_input.libraries:
            archive = library.static_library or library.pic_static_library
            if archive != None and not library.alwayslink:
                library = cc_common.create_library_to_link(
                    actions = ctx.actions,
                    static_library = archive,
                    alwayslink = True,
                )
            libraries.append(library)
        inputs.append(cc_common.create_linker_input(
            owner = linker_input.owner,
            libraries = depset(libraries),
            user_link_flags = linker_input.user_link_flags,
            additional_inputs = depset(linker_input.additional_inputs),
        ))
    return CcInfo(
        compilation_context = cc_info.compilation_context,
        linking_context = cc_common.create_linking_context(linker_inputs = depset(inputs)),
    )

def _framework_cell_impl(ctx):
    got = ctx.attr.target
    if got == "":
        fail("apple_ios_xcframework: the framework library builds for no iOS platform here; build the framework target, which selects each platform")
    if got not in ctx.attr.platforms:
        fail("apple_ios_xcframework: this build targets {}, outside the framework platforms {}".format(got, ", ".join(ctx.attr.platforms)))
    library = ctx.attr.library
    platform = IOS_PLATFORMS[got]
    xcode_config, xcode = resolved_xcode(ctx, "apple_ios_xcframework", "framework")
    report = check_cell(
        ctx,
        "apple_ios_xcframework",
        got,
        platform.sdk,
        platform.mach_o_platform,
        platform.arch,
        ios_platform(platform),
        apple_common.platform_type.ios,
        "AppleIosLibraryCell",
        xcode_config,
        xcode,
        library_archives("apple_ios_xcframework", library),
    )
    return cell_providers(ctx, [_forced(ctx, library[CcInfo])], report)

_framework_cell = rule(
    implementation = _framework_cell_impl,
    doc = "Checks and forwards the framework library for one iOS platform.",
    attrs = XCODE_CHECK_ATTRS | {
        "library": attr.label(
            doc = "Rust static library target checked and forwarded for each platform.",
            mandatory = True,
            providers = [CcInfo],
        ),
        "platforms": attr.string_list(
            doc = "The iOS platforms the framework declares.",
            mandatory = True,
        ),
        "target": attr.string(
            doc = "The iOS platform this build targets, or empty for another OS.",
            mandatory = True,
        ),
    },
    fragments = ["apple"],
)

AppleIosDeviceAppInfo = provider(
    doc = "One ad hoc signed device app ready for an explicit export.",
    fields = {
        "bundle_id": "The app bundle identifier.",
        "ipa": "The ad hoc signed .ipa File.",
        "profile": "The declared .mobileprovision File.",
    },
)

def _device_app_impl(ctx):
    bundle = ctx.attr.bundle
    ipas = [file for file in bundle[DefaultInfo].files.to_list() if file.extension == "ipa"]
    if len(ipas) != 1:
        fail("apple_ios_app: '{}' built {} .ipa outputs, want exactly one".format(display(bundle.label), len(ipas)))
    ipa = ctx.actions.declare_file(ctx.label.name + ".ipa")
    ctx.actions.symlink(output = ipa, target_file = ipas[0])
    providers = [
        DefaultInfo(
            files = depset([ipa]),
            runfiles = ctx.runfiles(files = [ipa]).merge(bundle[DefaultInfo].default_runfiles),
        ),
        AppleIosDeviceAppInfo(
            bundle_id = bundle[AppleBundleInfo].bundle_id,
            ipa = ipa,
            profile = ctx.file.profile,
        ),
        bundle[AppleBundleInfo],
        dx_quality_sources(ctx.files.srcs + ctx.files.hdrs, CC_AND_OBJC_SOURCE_SPECS, str(ctx.label)),
    ]
    if OutputGroupInfo in bundle:
        providers.append(bundle[OutputGroupInfo])
    return providers

_APP_ATTRS = {
    "bundle": attr.label(
        doc = "The upstream ios_application.",
        mandatory = True,
        providers = [AppleBundleInfo],
    ),
    "hdrs": attr.label_list(doc = "Headers of the app entry point.", allow_files = True),
    "srcs": attr.label_list(doc = "Sources of the app entry point.", allow_files = True),
    "upstream": attr.label(
        doc = "The objc_library of the app entry point.",
        providers = [CcInfo],
    ),
} | PLATFORMS_ATTRS

_device_app = rule(
    implementation = _device_app_impl,
    doc = "Builds one device app bundle signed ad hoc whatever signing flags are set.",
    cfg = ios_app_transition(),
    attrs = _APP_ATTRS | {
        "profile": attr.label(
            doc = "The declared .mobileprovision file.",
            allow_single_file = [".mobileprovision"],
        ),
    },
)

def _simulator_app_impl(ctx):
    return simulator_app_providers(ctx, ctx.attr.bundle) + [
        dx_quality_sources(ctx.files.srcs + ctx.files.hdrs, CC_AND_OBJC_SOURCE_SPECS, str(ctx.label)),
    ]

_simulator_app = simulator_app_rule(
    implementation = _simulator_app_impl,
    doc = "Builds one simulator app bundle for the declared platform whatever platform flags are set.",
    cfg = ios_app_transition(),
    attrs = _APP_ATTRS,
)

def apple_ios_app(
        name,
        library = None,
        frameworks = [],
        entry = None,
        srcs = None,
        hdrs = [],
        deps = None,
        platforms = [],
        bundle_id = "",
        version = "",
        min_os = {},
        resources = [],
        infoplists = [],
        families = ["iphone"],
        entitlements = None,
        provisioning_profile = None,
        tags = None,
        testonly = None,
        visibility = None):
    """Builds one upstream iOS application bundle."""
    ios_version = require_min_os_version("apple_ios_app", name, "ios", min_os)
    dx_require_plain_list("apple_ios_app", name, "frameworks", frameworks)
    dx_require_plain_list("apple_ios_app", name, "resources", resources)
    dx_require_plain_list("apple_ios_app", name, "srcs", srcs)
    srcs = srcs or []
    deps = deps or []
    tags = tags or []
    composed = library != None or len(frameworks) > 0 or entry != None
    names = platform_names(platforms)
    selected = names if not ios_platform_errors("apple_ios_app", names) else []
    _app_selection(
        name = name + "_selection" if composed else name,
        bundle_id = bundle_id,
        entitlements = label_text(entitlements),
        entry = label_text(entry),
        framework_imports = [label_text(framework) for framework in frameworks],
        library = label_text(library),
        min_os = min_os,
        platforms = names,
        provisioning_profile = label_text(provisioning_profile),
        resources = [label_text(resource) for resource in resources],
        srcs = [label_text(src) for src in srcs],
        version = version,
        tags = ["manual"] if composed else tags,
        testonly = testonly,
        visibility = ["//visibility:private"] if composed else visibility,
    )
    if not composed:
        return
    _library_cell(
        name = name + "_library",
        frameworks = frameworks,
        library = library,
        platforms = names,
        target = TARGET_PLATFORM,
        tags = ["manual"],
        testonly = testonly,
        visibility = ["//visibility:private"],
    )
    if entry == None:
        app_objc_library(
            name = name + "_entry",
            srcs = srcs,
            hdrs = hdrs,
            deps = [
                ":" + name + "_selection",
                ":" + name + "_library",
            ] + frameworks + deps,
            testonly = testonly,
            target_compatible_with = APPLE_BUILD_HOST,
        )
        app_deps = [":" + name + "_entry"]
        upstream = ":" + name + "_entry"
    else:
        upstream = None
        app_deps = [
            entry,
            ":" + name + "_selection",
            ":" + name + "_library",
        ] + frameworks + deps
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
    app = {
        "bundle": ":" + name + "_bundle",
        "hdrs": hdrs,
        "min_os": {"ios": ios_version},
        "srcs": srcs,
        "tags": tags,
        "target_compatible_with": APPLE_BUILD_HOST,
        "testonly": testonly,
        "upstream": upstream,
        "visibility": visibility,
    } | platforms_kwargs(selected)
    if selected and IOS_PLATFORMS[selected[0]].variant == "device":
        ios_application(
            name = name + "_bundle",
            bundle_id = bundle_id,
            bundle_name = name,
            entitlements = entitlements,
            entitlements_validation = "error",
            families = families,
            infoplists = infoplists,
            minimum_os_version = ios_version,
            provisioning_profile = provisioning_profile,
            resources = resources,
            version = ":" + name + "_version",
            deps = app_deps,
            tags = ["manual"],
            testonly = testonly,
            target_compatible_with = APPLE_BUILD_HOST,
            visibility = ["//visibility:private"],
        )
        dx_declare_checked(_device_app, name = name, checks = APPLE_CHECKS, profile = provisioning_profile, **app)
        return
    ios_application(
        name = name + "_bundle",
        bundle_id = bundle_id,
        bundle_name = name,
        entitlements = entitlements,
        families = families,
        infoplists = infoplists,
        minimum_os_version = ios_version,
        provisioning_profile = provisioning_profile,
        resources = resources,
        version = ":" + name + "_version",
        deps = app_deps,
        tags = ["manual"],
        testonly = testonly,
        target_compatible_with = APPLE_BUILD_HOST,
        visibility = visibility,
    )
    dx_declare_checked(_simulator_app, name = name, checks = APPLE_CHECKS, **app)

def _xctest_selection_impl(ctx):
    failures = ios_test_errors(ctx.attr.device_type, ctx.attr.os_version, ctx.attr.min_os)
    failures.extend(ios_test_source_errors(ctx.attr.srcs, ctx.attr.dep_labels))
    if len(failures) > 0:
        fail("; ".join(failures))
    return [CcInfo()]

_xctest_selection = rule(
    implementation = _xctest_selection_impl,
    doc = "Fails analysis when an iOS app test declaration is invalid.",
    attrs = {
        "device_type": attr.string(
            doc = "Simulator device type to run tests on, such as iPhone 16.",
            mandatory = True,
        ),
        "dep_labels": attr.string_list(
            doc = "Label texts of test modules.",
            mandatory = True,
        ),
        "min_os": attr.string_dict(
            doc = "Oldest iOS version the test runs on, such as {\"ios\": \"18.0\"}. Empty means the floor.",
            mandatory = True,
        ),
        "os_version": attr.string(
            doc = "Simulator runtime version to run tests on, such as 18.5.",
            mandatory = True,
        ),
        "srcs": attr.string_list(
            doc = "Label texts of native XCTest sources.",
            mandatory = True,
        ),
    },
)

def ios_xctest_selection(name, device_type, os_version, srcs, deps, min_os = {}):
    """Fails analysis when an iOS app test declaration is invalid."""
    dx_require_plain_list("apple_ios_app_test", name, "srcs", srcs)
    dx_require_plain_list("apple_ios_app_test", name, "deps", deps)
    _xctest_selection(
        name = name,
        device_type = device_type,
        min_os = min_os,
        os_version = os_version,
        srcs = [label_text(src) for src in srcs],
        dep_labels = [label_text(dep) for dep in deps],
        tags = ["manual"],
        testonly = True,
        visibility = ["//visibility:private"],
    )

_CREATE_SIMULATOR = "  simulator_id=\"$(SIMULATOR_DEVICE_TYPE="

_XCODEBUILD = """  xcodebuild test-without-building "${args[@]}" \\
    2>&1 | tee -i "$testlog" || test_exit_code=$?
"""

def _runner_script(ctx, template):
    """Returns the runner script with xcodebuild under its watcher, and the lock of a declared simulator open on descriptor 9 before the claim hook starts."""

    # Why: the watcher copies files from the directory that the script removes when it exits. Bash holds a trap back until a pipeline in the foreground ends, but can run it before the pipeline starts, so the trap only takes a note.
    substitutions = {
        _XCODEBUILD: """  stopped=false
  trap 'stopped=true' TERM
  bash "{}" "$test_tmp_dir/derived_data" "$TEST_UNDECLARED_OUTPUTS_DIR" xcodebuild test-without-building "${{args[@]}}" \\
    8>&2 2>&1 | tee -i "$testlog" || test_exit_code=$?
  [[ "$stopped" == false ]] || exit 143
  trap - TERM
""".format(ctx.file._xcodebuild_watch.short_path),
    }
    if ctx.attr.claim_simulator:
        claim = ctx.executable.claim_simulator.short_path
        device = ctx.attr.runner[AppleDeviceTestRunnerInfo]

        # Why: a hook ends before the test starts, so the script itself must hold the lock. The claim hook fails when the script lacks these lines.
        substitutions[_CREATE_SIMULATOR] = """  simulator_lock="$(SIMULATOR_DEVICE_TYPE="{}" SIMULATOR_OS_VERSION="{}" "{}" --lock-file)"
  exec 9>>"$simulator_lock"
""".format(device.device_type, device.os_version, claim) + _CREATE_SIMULATOR
    script = ctx.actions.declare_file(ctx.label.name + ".sh")
    ctx.actions.expand_template(template = template, output = script, substitutions = substitutions)
    return script

def _test_action_runner_impl(ctx):
    runner = ctx.attr.runner
    info = runner[AppleTestRunnerInfo]
    simulator = {"resources:ios_simulator:1": ""} if ctx.attr.claim_simulator else {}
    requirements = dx_test_requirements(ctx.attr.test_resources, dict(info.execution_requirements or {}) | simulator)
    script = _runner_script(ctx, info.test_runner_template)
    providers = [
        DefaultInfo(
            files = depset([script]),
            runfiles = ctx.runfiles([ctx.file._xcodebuild_watch]).merge(runner[DefaultInfo].default_runfiles),
        ),
        apple_provider.make_apple_test_runner_info(
            execution_environment = info.execution_environment,
            execution_requirements = requirements,
            test_environment = info.test_environment,
            test_runner_template = script,
        ),
    ]
    if AppleDeviceTestRunnerInfo in runner:
        providers.append(runner[AppleDeviceTestRunnerInfo])
    return providers

test_action_runner = rule(
    implementation = _test_action_runner_impl,
    doc = "Forwards an Apple test runner, adds the reservations of the test and its simulator to the test action alone, locks a declared simulator, and keeps what explains a failed or stopped xcodebuild.",
    attrs = {
        "claim_simulator": attr.label(
            cfg = "exec",
            doc = "The runner's create hook when the test runs in the simulator the machine declares, which one app test uses at a time.",
            executable = True,
        ),
        "runner": attr.label(
            doc = "Upstream Apple test runner.",
            mandatory = True,
            providers = [AppleTestRunnerInfo],
        ),
        "_xcodebuild_watch": attr.label(
            allow_single_file = True,
            default = Label(":xcodebuild_watch"),
        ),
    } | dx_test_resources_attr(),
)

def _simulator_sources_impl(ctx):
    return [dx_quality_sources(ctx.files.srcs, CC_AND_OBJC_SOURCE_SPECS, str(ctx.label))]

_simulator_sources = rule(
    implementation = _simulator_sources_impl,
    doc = "Holds the native sources of an iOS app test or XCFramework for its checks, which compile them for the iOS simulator whatever platform flags are set.",
    cfg = ios_app_transition(),
    attrs = {
        "srcs": attr.label_list(doc = "Native sources.", allow_files = True),
        "upstream": attr.label(
            doc = "The objc_library of the sources.",
            providers = [CcInfo],
        ),
    } | PLATFORMS_ATTRS,
)

def _declare_simulator_checks(name, public_name, srcs, tags, **kwargs):
    dx_declare_checked(
        _simulator_sources,
        name = name,
        checks = APPLE_CHECKS,
        srcs = srcs,
        tags = dx_public_tags(public_name, tags),
        target_compatible_with = APPLE_BUILD_HOST,
        visibility = ["//visibility:private"],
        **(kwargs | platforms_kwargs(["ios_sim_arm64"])),
    )

def apple_ios_app_test(
        name,
        app,
        srcs = None,
        min_os = {},
        device_type = "",
        os_version = "",
        deps = None,
        tags = None,
        visibility = None,
        **kwargs):
    """Runs XCTest cases inside one app on a declared simulator device and runtime."""
    simulator = test_simulator(name + "_declared_simulator", device_type, os_version)
    ios_version = require_min_os_version("apple_ios_app_test", name, "ios", min_os)
    srcs = srcs or []
    deps = deps or []
    tags = tags or []
    ios_xctest_selection(
        name = name + "_selection",
        min_os = min_os,
        device_type = device_type,
        os_version = os_version,
        srcs = srcs,
        deps = deps,
    )
    if len(srcs) > 0:
        app_objc_library(
            name = name + "_lib",
            srcs = srcs,
            deps = [":" + name + "_selection"] + deps,
            testonly = True,
            target_compatible_with = APPLE_BUILD_HOST,
        )
        _declare_simulator_checks(
            name = name + "_sources",
            min_os = {"ios": ios_version},
            public_name = name,
            srcs = srcs,
            tags = dx_without_resource_tags(tags),
            testonly = True,
            upstream = ":" + name + "_lib",
        )
        test_deps = [":" + name + "_lib"]
    else:
        test_deps = [":" + name + "_selection"] + deps
    ios_xctestrun_runner(
        name = name + "_runner",
        clean_up_simulator_action = simulator.clean_up,
        create_simulator_action = simulator.create,
        device_type = device_type,
        export_covered_binaries = True,
        os_version = os_version,
        post_action = Label("//tools/coverage/collect:apple_post_action"),
        post_action_determines_exit_code = True,
        reuse_simulator = False,
        tags = ["manual"],
        testonly = True,
        visibility = ["//visibility:private"],
    )
    test_action_runner(
        name = name + "_cpu_runner",
        claim_simulator = simulator.claim,
        runner = ":" + name + "_runner",
        test_resources = dx_test_resources(kwargs.get("size", "medium"), tags),
        tags = ["manual"],
        testonly = True,
        visibility = ["//visibility:private"],
    )
    env = kwargs.pop("env", {})
    compatible_with = kwargs.pop("target_compatible_with", None) or []
    kwargs.update(ios_test_coverage_kwargs(env))
    host = native.package_relative_label(app)
    host = host.same_package_label(host.name + "_bundle")
    ios_unit_test(
        name = name,
        minimum_os_version = ios_version,
        runner = ":" + name + "_cpu_runner",
        test_host = host,
        deps = test_deps,
        tags = dx_without_resource_tags(tags),
        target_compatible_with = compatible_with + APPLE_BUILD_HOST,
        visibility = visibility,
        **kwargs,
    )

def _framework_selection_impl(ctx):
    failures = ios_xcframework_errors(struct(
        bundle_id = ctx.attr.bundle_id,
        bundle_name = ctx.attr.bundle_name,
        hdrs = list(ctx.attr.hdrs),
        library = ctx.attr.library,
        min_os = ctx.attr.min_os,
        platforms = list(ctx.attr.platforms),
        resources = list(ctx.attr.resources),
        version = ctx.attr.version,
    ))
    if len(failures) > 0:
        fail("; ".join(failures))
    return []

_framework_selection = rule(
    implementation = _framework_selection_impl,
    doc = "Fails analysis when an iOS framework declaration is invalid.",
    attrs = {
        "bundle_id": attr.string(
            doc = "Reverse DNS bundle identifier of the framework.",
            mandatory = True,
        ),
        "bundle_name": attr.string(
            doc = "Module name of the framework, defaulting to the target name.",
            mandatory = True,
        ),
        "hdrs": attr.string_list(
            doc = "Public header file names listed in the framework module map.",
            mandatory = True,
        ),
        "library": attr.string(
            doc = "Label text of the Rust static library the framework wraps.",
            mandatory = True,
        ),
        "min_os": attr.string_dict(
            doc = "Oldest iOS version the framework runs on, such as {\"ios\": \"18.0\"}. Empty means the floor.",
            mandatory = True,
        ),
        "platforms": attr.string_list(
            doc = "Names of the platforms attr, or label texts of platforms without a name.",
            mandatory = True,
        ),
        "resources": attr.string_list(
            doc = "Label texts of resource files bundled into the framework.",
            mandatory = True,
        ),
        "version": attr.string(doc = "Bundle version string of the framework.", mandatory = True),
    },
)

def _xcframework_check_impl(ctx):
    archives = [file for file in ctx.attr.xcframework[DefaultInfo].files.to_list() if file.basename.endswith(".xcframework.zip")]
    if len(archives) != 1:
        fail("apple_ios_xcframework: {} built {} .xcframework.zip outputs, want exactly one".format(
            display(ctx.attr.xcframework.label),
            len(archives),
        ))
    xcode_config, xcode = resolved_xcode(ctx, "apple_ios_xcframework", "framework")
    report = ctx.actions.declare_file(ctx.label.name + "_xcframework.txt")
    out = ctx.actions.declare_file(ctx.label.name + ".xcframework.zip")
    args = ctx.actions.args()
    args.add("apple_ops")
    args.add("xcframework-check")
    args.add(report)
    args.add(out)
    args.add(archives[0])
    args.add_all([
        ctx.attr.bundle_name,
        ctx.attr.bundle_id,
        ctx.attr.version,
        min_os_version("ios", ctx.attr.min_os),
        xcode,
        ",".join(ctx.attr.platforms),
        "\n".join(flat_resources(ctx.files.resources)),
    ])
    header_names = sorted([header.basename for header in ctx.files.hdrs])
    header_failures = ios_xcframework_header_name_errors(header_names, ctx.attr.bundle_name)
    if len(header_failures) > 0:
        fail("; ".join(header_failures))
    args.add_all(header_names)
    env = {"PATH": NO_PATH}
    env.update(apple_common.apple_host_system_env(xcode_config))
    ctx.actions.run(
        executable = ctx.executable._dx,
        arguments = [args],
        inputs = archives,
        outputs = [report, out],
        env = env,
        execution_requirements = xcode_config.execution_info(),
        mnemonic = "AppleXcframeworkCheck",
        resource_set = dx_heavy_resources,
        progress_message = "Checking the XCFramework slices of %{label}",
    )
    return [DefaultInfo(files = depset([out, report]))]

_xcframework_check = rule(
    implementation = _xcframework_check_impl,
    doc = "Checks the slices of one XCFramework and repacks it.",
    cfg = xcode_transition,
    attrs = XCODE_CHECK_ATTRS | {
        "bundle_id": attr.string(
            doc = "Reverse DNS bundle identifier of the XCFramework.",
            mandatory = True,
        ),
        "bundle_name": attr.string(
            doc = "Module name of the framework, defaulting to the target name.",
            mandatory = True,
        ),
        "hdrs": attr.label_list(
            doc = "Public header files checked against the framework module map.",
            allow_files = [".h"],
        ),
        "min_os": attr.string_dict(
            doc = "Oldest iOS version the XCFramework runs on. Empty means the floor.",
            mandatory = True,
        ),
        "platforms": attr.string_list(
            doc = "The iOS platforms the XCFramework must hold a slice for.",
            mandatory = True,
        ),
        "resources": attr.label_list(
            doc = "Resource files bundled into the XCFramework.",
            allow_files = True,
        ),
        "selection": attr.label(
            doc = "Selection target whose validation runs before the slice check.",
            mandatory = True,
        ),
        "version": attr.string(
            doc = "Bundle version string of the XCFramework.",
            mandatory = True,
        ),
        "xcframework": attr.label(
            doc = "Packaged XCFramework target whose slices are checked and repacked.",
            mandatory = True,
        ),
    },
    fragments = ["apple"],
)

def _slices(names):
    ios = {}
    for name in names:
        if name in IOS_PLATFORMS:
            platform = IOS_PLATFORMS[name]
            arches = ios.setdefault(platform.variant, [])
            if platform.arch not in arches:
                arches.append(platform.arch)
    return ios

def apple_ios_xcframework(
        name,
        library = None,
        hdrs = [],
        deps = None,
        bundle_id = "",
        bundle_name = "",
        version = "",
        min_os = {},
        platforms = [],
        resources = [],
        infoplists = [],
        tags = None,
        testonly = None,
        visibility = None):
    """Builds and checks one XCFramework over a Rust static library and public headers."""
    dx_require_plain_list("apple_ios_xcframework", name, "hdrs", hdrs)
    dx_require_plain_list("apple_ios_xcframework", name, "resources", resources)
    ios_version = require_min_os_version("apple_ios_xcframework", name, "ios", min_os)
    deps = deps or []
    tags = tags or []
    module = bundle_name or name
    names = platform_names(platforms)
    _framework_selection(
        name = name + "_selection" if library != None else name,
        bundle_id = bundle_id,
        bundle_name = module,
        hdrs = [label_text(header) for header in hdrs],
        library = label_text(library),
        min_os = min_os,
        platforms = names,
        resources = [label_text(resource) for resource in resources],
        version = version,
        tags = ["manual"] if library != None else tags,
        testonly = testonly,
        visibility = ["//visibility:private"] if library != None else visibility,
    )
    if library == None:
        return
    _framework_cell(
        name = name + "_library",
        library = library,
        platforms = names,
        target = TARGET_PLATFORM,
        tags = ["manual"],
        testonly = testonly,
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
    if hdrs:
        app_objc_library(
            name = name + "_headers_lib",
            hdrs = hdrs,
            deps = deps,
            testonly = testonly,
            target_compatible_with = APPLE_BUILD_HOST,
        )
        _declare_simulator_checks(
            name = name + "_headers",
            min_os = {"ios": ios_version},
            public_name = name,
            srcs = hdrs,
            tags = tags,
            testonly = testonly,
            upstream = ":" + name + "_headers_lib",
        )
    if len(infoplists) == 0:
        write_file(
            name = name + "_infoplist",
            out = name + "_Info.plist",
            content = [info_plist("FMWK")],
            testonly = testonly,
            visibility = ["//visibility:private"],
        )
        infoplists = [":" + name + "_infoplist"]
    apple_xcframework(
        name = name + "_bundle",
        bundle_id = bundle_id,
        bundle_name = module,
        data = resources,
        infoplists = infoplists,
        ios = _slices(names),
        minimum_os_versions = {"ios": ios_version},
        public_hdrs = hdrs,
        version = ":" + name + "_version",
        deps = [":" + name + "_library"] + deps,
        tags = ["manual"],
        testonly = testonly,
        target_compatible_with = APPLE_BUILD_HOST,
        visibility = ["//visibility:private"],
    )
    _xcframework_check(
        name = name,
        bundle_id = bundle_id,
        bundle_name = module,
        hdrs = hdrs,
        min_os = min_os,
        platforms = names,
        resources = resources,
        selection = ":" + name + "_selection",
        version = version,
        xcframework = ":" + name + "_bundle",
        tags = tags,
        testonly = testonly,
        target_compatible_with = APPLE_BUILD_HOST,
        visibility = visibility,
    )
