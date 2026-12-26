"""Android application packaging over the qualified upstream backend."""

load("@rules_android//providers:providers.bzl", "AndroidBundleInfo", "ApkInfo")
load("@rules_android//rules:rules.bzl", "android_binary")
load("@rules_android//rules/android_application:android_application_rule.bzl", "android_application")
load("@rules_java//java/common:java_common.bzl", "java_common")
load("//android/private/library:defs.bzl", "SDK_COMPATIBLE_WITH")
load("//android/private/library:sdk_api.bzl", "SDK_TOOLCHAIN_TYPE")
load("//android/private/platforms:defs.bzl", "api_floor")
load("//android/private/sdk:repos.bzl", "BUILD_TOOLS", "SDK_PLATFORM")
load("//cli/launcher:defs.bzl", "RUNTIME_LAUNCHER_ATTRS", "runtime_launcher")
load("//core:platform.bzl", "platform_labels")
load("//core:resources.bzl", "dx_heavy_resources")
load("//core:rlocation.bzl", "runfiles_path")
load("//core/quality:sources.bzl", "single_target")
load("//platforms/private:min_os.bzl", "min_os_value")
load(":repos.bzl", "ABI_PLATFORMS", "abi_errors", "abi_platforms", "app_id_errors", "manifest_lib_name")
load(":validate.bzl", "android_aab_check_errors", "android_apk_errors", "android_apk_manifest_errors", "android_apk_own_manifest_errors", "android_apk_set_errors", "android_release_sign_errors", "min_os_errors")

visibility(["//android", "//android/tests"])

_TARGET_SDK = SDK_PLATFORM.removeprefix("android-")

_ZIPALIGN = Label("@dx_android_sdk//:zipalign")

_APKSIGNER_JAR = Label("@dx_android_sdk//:apksigner_jar")

_JAVA_RUNTIME = Label("@rules_java//toolchains:current_java_runtime")

_BUNDLETOOL = Label("//android/private/packaging:bundletool")

_DEBUG_KEYSTORE = Label("@rules_android//tools/android:debug_keystore")

_DX = Label("@dx_prebuilt//dx:android_ops")

_ADB = Label("@dx_android_sdk//:adb")

def _xml_attr(text):
    return text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace("\"", "&quot;")

def apk_manifest_text(app_id, activity, api_level, library, permissions, version_code, version_name):
    """Returns the AndroidManifest.xml text android_apk generates."""
    lines = [
        "<manifest xmlns:android=\"http://schemas.android.com/apk/res/android\"",
        "    package=\"" + _xml_attr(app_id) + "\"",
        "    android:versionCode=\"" + str(version_code) + "\"",
        "    android:versionName=\"" + _xml_attr(version_name) + "\">",
        "",
        "    <uses-sdk android:minSdkVersion=\"" + str(api_level) +
        "\" android:targetSdkVersion=\"" + _TARGET_SDK + "\" />",
        "",
    ]
    for permission in permissions:
        lines.append("    <uses-permission android:name=\"" + _xml_attr(permission) + "\" />")
    if len(permissions) > 0:
        lines.append("")
    lines.extend([
        "    <application android:label=\"@string/app_name\">",
        "        <activity android:name=\"" + _xml_attr(activity) + "\"",
        "            android:exported=\"true\"",
        "            android:configChanges=\"orientation|keyboardHidden|screenSize\">",
        "            <meta-data android:name=\"android.app.lib_name\" android:value=\"" + _xml_attr(library) + "\" />",
        "            <intent-filter>",
        "                <action android:name=\"android.intent.action.MAIN\" />",
        "                <category android:name=\"android.intent.category.LAUNCHER\" />",
        "            </intent-filter>",
        "        </activity>",
        "    </application>",
        "</manifest>",
        "",
    ])
    return "\n".join(lines)

def _apk_validation_impl(ctx):
    failures = android_apk_errors(
        ctx.attr.apk_name,
        ctx.attr.app_id,
        ctx.attr.abis,
        ctx.attr.min_os,
        ctx.attr.version_code,
    ) + ctx.attr.own_manifest_errors
    if len(failures) > 0:
        fail("; ".join(failures))
    return []

_apk_validation = rule(
    implementation = _apk_validation_impl,
    doc = "Fails analysis when an APK package declaration is invalid.",
    attrs = {
        "abis": attr.string_list(
            doc = "ABIs the APK packages, checked for validity.",
            mandatory = True,
        ),
        "apk_name": attr.string(
            doc = "Name of the APK file, checked for validity.",
            mandatory = True,
        ),
        "app_id": attr.string(
            doc = "Application id of the APK, checked for validity.",
            mandatory = True,
        ),
        "min_os": attr.string_dict(doc = "Minimum OS version of the APK, checked for validity."),
        "own_manifest_errors": attr.string_list(doc = "Errors of the attributes that need the generated manifest."),
        "version_code": attr.int(
            doc = "Integer version code of the APK, checked for validity.",
            mandatory = True,
        ),
    },
)

def _apk_manifest_impl(ctx):
    failures = android_apk_manifest_errors(ctx.attr.app_id, ctx.attr.min_os, ctx.attr.version_code, ctx.attr.activity)
    if len(failures) > 0:
        fail("; ".join(failures))
    content = apk_manifest_text(
        ctx.attr.app_id,
        ctx.attr.activity,
        int(ctx.attr.min_os.get("android", api_floor())),
        ctx.attr.library,
        ctx.attr.permissions,
        ctx.attr.version_code,
        ctx.attr.version_name,
    )
    ctx.actions.write(output = ctx.outputs.manifest, content = content)
    return []

_apk_manifest = rule(
    implementation = _apk_manifest_impl,
    doc = "Writes the AndroidManifest.xml for one APK.",
    attrs = {
        "activity": attr.string(
            doc = "Fully qualified activity class the manifest launches.",
            mandatory = True,
        ),
        "app_id": attr.string(doc = "Application id written into the manifest.", mandatory = True),
        "library": attr.string(doc = "Native library name the activity loads.", mandatory = True),
        "min_os": attr.string_dict(doc = "Minimum OS version written into the manifest."),
        "permissions": attr.string_list(
            doc = "Android permissions requested by the manifest.",
            mandatory = True,
        ),
        "version_code": attr.int(
            doc = "Integer version code written into the manifest.",
            mandatory = True,
        ),
        "version_name": attr.string(
            doc = "Human-readable version name written into the manifest.",
            mandatory = True,
        ),
    },
    outputs = {"manifest": "%{name}.xml"},
)

def _abis_for_platforms(platforms):
    """Returns the ABI name of each platform; a platform without one stays as its label for abi_errors."""
    if type(platforms) != "list":
        return platforms
    by_label = {label: abi for abi, label in ABI_PLATFORMS.items()}
    return [by_label.get(str(label), str(label)) for label in platform_labels(platforms)]

def android_apk(
        name,
        app_id,
        deps,
        platforms = ["android_arm64", "android_x86_64"],
        activity = None,
        assets = [],
        assets_dir = "",
        custom_package = "",
        manifest = None,
        min_os = {},
        permissions = None,
        resource_files = [],
        version_code = None,
        version_name = None,
        visibility = None,
        tags = None,
        **kwargs):
    """Packages one APK and one unsigned App Bundle from native CcInfo deps. activity, permissions, version_code and version_name fill the generated manifest and cannot be set with your own manifest."""
    tags = tags or []
    own_manifest_errors = android_apk_own_manifest_errors(
        manifest,
        kwargs.get("manifest_values"),
        {
            "activity": activity,
            "permissions": permissions,
            "version_code": version_code,
            "version_name": version_name,
        },
    )
    version_code = 1 if version_code == None else version_code
    manifest_values = dict(kwargs.pop("manifest_values", None) or {}, applicationId = app_id)
    testonly = kwargs.get("testonly", False)
    compatible = kwargs.pop("target_compatible_with", []) + SDK_COMPATIBLE_WITH
    inner = ":" + name + "_bin"
    abis = _abis_for_platforms(platforms)
    package = custom_package if custom_package != "" else app_id
    _apk_validation(
        name = name + "_validation",
        abis = abis,
        apk_name = name,
        app_id = app_id,
        min_os = min_os,
        own_manifest_errors = own_manifest_errors,
        version_code = version_code,
        tags = tags,
        target_compatible_with = compatible,
        testonly = testonly,
        visibility = ["//visibility:private"],
    )
    if manifest == None:
        manifest = ":" + name + "_manifest"
        _apk_manifest(
            name = name + "_manifest",
            activity = "android.app.NativeActivity" if activity == None else activity,
            app_id = app_id,
            library = manifest_lib_name(name),
            min_os = min_os,
            permissions = permissions or [],
            version_code = version_code,
            version_name = "1.0" if version_name == None else version_name,
            tags = tags,
            target_compatible_with = compatible,
            testonly = testonly,
            visibility = ["//visibility:private"],
        )
    _apk_file(
        name = name + "_file",
        src = ":" + name,
        tags = tags,
        target_compatible_with = compatible,
        testonly = testonly,
        visibility = visibility,
    )
    _apk_file(
        name = name + "_unsigned_file",
        src = ":" + name,
        unsigned = True,
        tags = tags,
        target_compatible_with = compatible,
        testonly = testonly,
        visibility = visibility,
    )
    plain = not _has_select([abis, app_id, min_os, version_code])
    invalid = own_manifest_errors != [] or (plain and len(android_apk_errors(name, app_id, abis, min_os, version_code)) > 0)
    android_application(
        name = name + "_bundle",
        base_module = inner,
        custom_package = package,
        manifest_values = manifest_values,
        tags = tags,
        target_compatible_with = compatible,
        testonly = testonly,
        visibility = ["//visibility:private"],
    )
    _aab_file(
        name = name + "_aab_file",
        abis = abis,
        min_os = min_os,
        src = None if invalid else ":" + name + "_bundle",
        validation = ":" + name + "_validation",
        tags = tags,
        target_compatible_with = compatible,
        testonly = testonly,
        visibility = visibility,
    )
    android_binary(
        name = name + "_bin",
        assets = assets,
        assets_dir = assets_dir,
        custom_package = package,
        manifest = manifest,
        manifest_values = manifest_values,
        resource_files = resource_files,
        deps = deps,
        tags = tags,
        target_compatible_with = compatible,
        visibility = ["//visibility:private"],
        **kwargs,
    )
    _android_apk(
        name = name,
        abis = abis,
        binary = None if invalid else inner,
        min_os = min_os,
        target_compatible_with = compatible,
        testonly = testonly,
        validation = ":" + name + "_validation",
        tags = tags,
        visibility = visibility,
    )

def _has_select(values):
    for value in values:
        if type(value) not in ["string", "int", "list", "dict"]:
            return True
    return False

_NATIVE_PLATFORMS = "//command_line_option:android_platforms"
_STARLARK_PLATFORMS = "@rules_android//flags:android_platforms"

_API_LEVEL = str(Label("//platforms:android_api_level"))

def abi_transition_settings(abis, min_os, settings):
    """Returns the platform and API level settings the ABI transition writes (pure, for tests)."""
    errors = abi_errors(abis) + min_os_errors(min_os)
    if len(errors) > 0:
        fail("; ".join(errors))
    platforms = abi_platforms(abis)
    return {
        _API_LEVEL: min_os_value("android", min_os.get("android", str(api_floor()))),
        _NATIVE_PLATFORMS: platforms or settings[_NATIVE_PLATFORMS],
        _STARLARK_PLATFORMS: platforms or settings[_STARLARK_PLATFORMS],
    }

def _abi_transition_impl(settings, attr):
    return abi_transition_settings(attr.abis, attr.min_os, settings)

_abi_transition = transition(
    implementation = _abi_transition_impl,
    inputs = [_STARLARK_PLATFORMS, _NATIVE_PLATFORMS],
    outputs = [_API_LEVEL, _STARLARK_PLATFORMS, _NATIVE_PLATFORMS],
)

def _android_apk_impl(ctx):
    outputs = []
    binary = single_target(ctx.attr.binary) if ctx.attr.binary else None
    if binary:
        for file in binary[DefaultInfo].files.to_list():
            if file.extension != "apk":
                continue
            suffix = "_unsigned.apk" if file.basename.endswith("_unsigned.apk") else ".apk"
            out = ctx.actions.declare_file(ctx.label.name + suffix)
            ctx.actions.symlink(output = out, target_file = file)
            outputs.append(out)
    providers = [DefaultInfo(files = depset(outputs))]
    if binary and ApkInfo in binary:
        providers.append(binary[ApkInfo])
    if binary and OutputGroupInfo in binary:
        providers.append(binary[OutputGroupInfo])
    return providers

_android_apk = rule(
    implementation = _android_apk_impl,
    doc = "Builds the inner android_binary for the selected ABIs.",
    attrs = {
        "abis": attr.string_list(default = [], doc = "ABIs the APK packages."),
        "binary": attr.label(cfg = _abi_transition, doc = "Inner android_binary."),
        "min_os": attr.string_dict(doc = "Minimum OS version the native libraries are built for."),
        "validation": attr.label(doc = "Selection target that fails analysis on a rejected package."),
    },
)

DxApkSetInfo = provider(
    doc = "A built APK set: the extracted split APK directory, the .apks archive, and the device spec.",
    fields = {
        "apks": "The .apks archive File.",
        "apks_dir": "Tree artifact of extracted split APKs.",
        "device_spec": "The device spec JSON File.",
    },
)

def _apk_set_dir_impl(ctx):
    src = ctx.attr.src
    if DxApkSetInfo not in src:
        fail("android_adb_install: '" + str(src.label) + "' is not an android_apk_set")
    return [DefaultInfo(files = depset([src[DxApkSetInfo].apks_dir]))]

_apk_set_dir = rule(
    implementation = _apk_set_dir_impl,
    doc = "Exposes the extracted split APK directory of an android_apk_set.",
    attrs = {
        "src": attr.label(doc = "An android_apk_set target.", allow_files = True, mandatory = True),
    },
)

def _apk_file_impl(ctx):
    src = ctx.attr.src
    kind = "unsigned" if ctx.attr.unsigned else "signed"
    apks = [
        file
        for file in src[DefaultInfo].files.to_list()
        if file.extension == "apk" and file.basename.endswith("_unsigned.apk") == ctx.attr.unsigned
    ]
    if len(apks) != 1:
        fail("android_apk_file: '" + str(src.label) + "' built " + str(len(apks)) + " " + kind + " apk files, want exactly one")
    return [DefaultInfo(files = depset(apks))]

_apk_file = rule(
    implementation = _apk_file_impl,
    doc = "Exposes the one signed or unsigned APK an android_binary builds.",
    attrs = {
        "src": attr.label(
            doc = "Target whose default outputs include the built APK.",
            allow_files = True,
            mandatory = True,
        ),
        "unsigned": attr.bool(
            doc = "Selects the unsigned APK instead of the signed one.",
            default = False,
        ),
    },
)

def _aab_file_impl(ctx):
    if ctx.attr.src == None or (type(ctx.attr.src) == "list" and len(ctx.attr.src) == 0):
        fail("android_aab_file: no app bundle; the package declaration was rejected")
    src = single_target(ctx.attr.src)
    if AndroidBundleInfo not in src:
        fail("android_aab_file: '" + str(src.label) + "' provides no app bundle")
    return [DefaultInfo(files = depset([src[AndroidBundleInfo].unsigned_aab]))]

_aab_file = rule(
    implementation = _aab_file_impl,
    doc = "Exposes the unsigned App Bundle of one android_application for the selected ABIs.",
    attrs = {
        "abis": attr.string_list(default = [], doc = "ABIs the bundle packages."),
        "min_os": attr.string_dict(doc = "Minimum OS version the native libraries are built for."),
        "src": attr.label(cfg = _abi_transition, doc = "android_application that builds the bundle; unset when validation rejects the package."),
        "validation": attr.label(doc = "Selection target that fails analysis on a rejected package."),
    },
)

def _adb_selection_impl(ctx):
    failures = []
    if ctx.attr.serial == "":
        failures.append("dx_android_adb: serial names the target device or emulator")
    if ctx.attr.require_install and ctx.attr.apk_count + ctx.attr.apk_set_count != 1:
        failures.append("dx_android_adb: install takes exactly one of apk or apk_set")
    if ctx.attr.app_id != "":
        failures.extend(app_id_errors(ctx.attr.app_id))
    if ctx.attr.require_activity and ctx.attr.activity == "":
        failures.append("dx_android_adb: activity must not be empty")
    for attr_name, value in [("serial", ctx.attr.serial), ("activity", ctx.attr.activity)]:
        if "\n" in value or "\r" in value:
            failures.append("dx_android_adb: " + attr_name + " must be one line")
    if len(failures) > 0:
        fail("; ".join(failures))
    return []

_adb_selection = rule(
    implementation = _adb_selection_impl,
    doc = "Fails analysis when an adb launcher declaration is invalid.",
    attrs = {
        "activity": attr.string(
            doc = "Activity launched on the device, required when require_activity is set.",
            default = "",
        ),
        "apk_count": attr.int(
            doc = "Number of apk attributes supplied to the install launcher.",
            default = 0,
        ),
        "apk_set_count": attr.int(
            doc = "Number of apk_set attributes supplied to the install launcher.",
            default = 0,
        ),
        "app_id": attr.string(
            doc = "Application id to launch, validated when non-empty.",
            default = "",
        ),
        "require_activity": attr.bool(
            doc = "Whether an empty activity fails analysis.",
            default = False,
        ),
        "require_install": attr.bool(
            doc = "Whether exactly one of apk or apk_set must be supplied.",
            default = False,
        ),
        "serial": attr.string(
            doc = "Device or emulator serial the adb operation targets.",
            default = "",
        ),
    },
)

def _adb_launcher_impl(ctx):
    lines = ["arg=adb"]
    files = []
    for flag, found in [("--adb=", ctx.files._adb), ("--apk=", ctx.files.apk), ("--apks=", ctx.files.apk_set)]:
        if len(found) > 0:
            lines.append("prefixed=" + flag + "\t" + runfiles_path(ctx.workspace_name, found[0].short_path))
            files.append(found[0])
    for flag, value in [("--op=", ctx.attr.op), ("--serial=", ctx.attr.serial), ("--app=", ctx.attr.app_id), ("--activity=", ctx.attr.activity)]:
        if value != "":
            lines.append("arg=" + flag + value)
    return [runtime_launcher(ctx, "android_ops", lines, [ctx.runfiles(files = files)])]

_adb_launcher = rule(
    implementation = _adb_launcher_impl,
    doc = "Launcher that runs one adb operation against one device.",
    executable = True,
    attrs = {
        "activity": attr.string(default = "", doc = "Activity the start operation launches."),
        "apk": attr.label(allow_files = True, doc = "The APK the install operation installs."),
        "apk_set": attr.label(allow_files = True, doc = "Directory of split APKs the install-multiple operation installs."),
        "app_id": attr.string(default = "", doc = "Application id the start operation launches."),
        "op": attr.string(mandatory = True, values = ["install", "install-multiple", "start", "log"], doc = "The adb operation."),
        "selection": attr.label(doc = "Selection target that fails analysis on a rejected declaration."),
        "serial": attr.string(default = "", doc = "Device or emulator serial the operation targets."),
        "_adb": attr.label(default = _ADB, cfg = "exec", allow_files = True, doc = "Pinned adb; empty without the platform-tools package."),
    } | RUNTIME_LAUNCHER_ATTRS,
)

def android_adb_install(name, apk = None, serial = "", apk_set = None, visibility = None):
    """Declares an explicit APK or APK set install launcher; nothing runs at build time."""
    _adb_selection(
        name = name + "_selection",
        apk_count = 0 if apk == None else 1,
        apk_set_count = 0 if apk_set == None else 1,
        require_install = True,
        serial = serial,
        tags = ["manual"],
        visibility = ["//visibility:private"],
    )
    apk_file = None
    apk_set_dir = None
    if apk_set != None:
        _apk_set_dir(
            name = name + "_apk_set",
            src = apk_set,
            tags = ["manual"],
            visibility = ["//visibility:private"],
        )
        apk_set_dir = ":" + name + "_apk_set"
    if apk != None:
        _apk_file(
            name = name + "_apk",
            src = apk,
            tags = ["manual"],
            visibility = ["//visibility:private"],
        )
        apk_file = ":" + name + "_apk"
    _adb_launcher(
        name = name,
        apk = apk_file,
        apk_set = apk_set_dir,
        op = "install" if apk != None else "install-multiple",
        selection = ":" + name + "_selection",
        serial = serial,
        tags = ["manual"],
        visibility = visibility,
    )

def android_adb_start(name, app_id, activity = "android.app.NativeActivity", serial = "", visibility = None):
    """Declares an explicit application launch launcher; nothing runs at build time."""
    _adb_selection(
        name = name + "_selection",
        activity = activity,
        app_id = app_id,
        require_activity = True,
        serial = serial,
        tags = ["manual"],
        visibility = ["//visibility:private"],
    )
    _adb_launcher(
        name = name,
        activity = activity,
        app_id = app_id,
        op = "start",
        selection = ":" + name + "_selection",
        serial = serial,
        tags = ["manual"],
        visibility = visibility,
    )

def android_adb_log(name, serial = "", visibility = None):
    """Declares an explicit logcat dump launcher; nothing runs at build time."""
    _adb_selection(
        name = name + "_selection",
        serial = serial,
        tags = ["manual"],
        visibility = ["//visibility:private"],
    )
    _adb_launcher(
        name = name,
        op = "log",
        selection = ":" + name + "_selection",
        serial = serial,
        tags = ["manual"],
        visibility = visibility,
    )

DEFAULT_SCHEMES = ["v1", "v2", "v3"]

def _sign_selection_impl(ctx):
    files = [file for file in ctx.attr.package[DefaultInfo].files.to_list() if file.extension in ["apk", "aab"]]
    if len(files) != 1:
        fail("android_sign: '" + str(ctx.attr.package.label) + "' built " + str(len(files)) + " .apk/.aab files, want exactly one; point package at one APK or App Bundle")
    if files[0].extension == "aab":
        if len(ctx.attr.schemes) > 0 or ctx.attr.min_sdk != 0:
            fail("android_sign: schemes and min_sdk apply to APKs only")
        return []
    failures = android_release_sign_errors(ctx.attr.schemes or DEFAULT_SCHEMES, ctx.attr.min_sdk)
    if len(failures) > 0:
        fail("; ".join(failures))
    return []

_sign_selection = rule(
    implementation = _sign_selection_impl,
    doc = "Fails analysis when a release signing declaration is invalid.",
    attrs = {
        "min_sdk": attr.int(
            doc = "Minimum SDK level the signature covers, zero leaves it unset.",
            default = 0,
        ),
        "package": attr.label(
            doc = "APK or App Bundle the release signing launcher signs.",
            allow_files = True,
            mandatory = True,
        ),
        "schemes": attr.string_list(
            doc = "Signature schemes to apply, such as v1, v2, and v3.",
        ),
    },
)

def _java_key(ctx, path):
    if path.startswith("/"):
        return path
    if path.startswith("external/"):
        return path.removeprefix("external/")
    return runfiles_path(ctx.workspace_name, path)

def _tool_line(ctx, flag, path):
    key = _java_key(ctx, path)
    if key.startswith("/"):
        return "arg=" + flag + key
    return "prefixed=" + flag + "\t" + key

def _sign_launcher_impl(ctx):
    is_apk = ctx.file.input.extension == "apk"
    java = ctx.attr._java_runtime[java_common.JavaRuntimeInfo]
    runfiles = [
        ctx.runfiles(files = [ctx.file.input], transitive_files = ctx.attr._java_runtime[DefaultInfo].files),
    ]
    lines = [
        "arg=sign-apk" if is_apk else "arg=sign-aab",
        _tool_line(ctx, "--apk=" if is_apk else "--aab=", ctx.file.input.short_path),
        _tool_line(ctx, "--java=", java.java_executable_runfiles_path),
    ]
    if is_apk:
        lines.append(_tool_line(ctx, "--zipalign=", ctx.file._zipalign.short_path))
        lines.append(_tool_line(ctx, "--apksigner-jar=", ctx.file._apksigner_jar.short_path))
        lines.append("arg=--build-tools=" + BUILD_TOOLS)
        if ctx.attr.min_sdk != 0:
            lines.append("arg=--min-sdk=" + str(ctx.attr.min_sdk))
        lines.append("arg=--schemes=" + ",".join(ctx.attr.schemes))
        runfiles.append(ctx.runfiles(files = [ctx.file._zipalign, ctx.file._apksigner_jar]))
    else:
        lines.append(_tool_line(ctx, "--bundletool=", ctx.executable._bundletool.short_path))
        runfiles.append(ctx.attr._bundletool[DefaultInfo].default_runfiles)
        runfiles.append(ctx.runfiles(files = [ctx.executable._bundletool]))
    return [runtime_launcher(ctx, "android_ops", lines, runfiles)]

_sign_launcher = rule(
    implementation = _sign_launcher_impl,
    doc = "Signing launcher whose tools (zipalign, apksigner, bundletool, JDK) are built for the execution platform.",
    executable = True,
    attrs = {
        "input": attr.label(allow_single_file = True, mandatory = True, doc = "The APK or AAB to sign."),
        "min_sdk": attr.int(default = 0, doc = "Lowest Android API level the signature must support."),
        "schemes": attr.string_list(doc = "APK signature schemes to use."),
        "selection": attr.label(doc = "Signing key selection to use."),
        "_apksigner_jar": attr.label(default = _APKSIGNER_JAR, cfg = "exec", allow_single_file = True),
        "_bundletool": attr.label(default = _BUNDLETOOL, cfg = "exec", executable = True),
        "_java_runtime": attr.label(default = _JAVA_RUNTIME, cfg = "exec", providers = [java_common.JavaRuntimeInfo]),
        "_zipalign": attr.label(default = _ZIPALIGN, cfg = "exec", allow_single_file = True),
    } | RUNTIME_LAUNCHER_ATTRS,
)

def android_sign(name, package, schemes = None, min_sdk = 0, testonly = None, visibility = None):
    """Declares an explicit release signing launcher for an APK or App Bundle; builds never sign or read keys."""
    _sign_selection(
        name = name + "_selection",
        package = package,
        min_sdk = min_sdk,
        schemes = schemes or [],
        tags = ["manual"],
        testonly = testonly,
        visibility = ["//visibility:private"],
    )
    _sign_launcher(
        name = name,
        input = package,
        selection = ":" + name + "_selection",
        min_sdk = min_sdk,
        schemes = schemes or DEFAULT_SCHEMES,
        tags = ["manual"],
        testonly = testonly,
        visibility = visibility,
    )

def _check_selection_impl(ctx):
    files = [file for file in ctx.attr.package[DefaultInfo].files.to_list() if file.extension in ["apk", "aab"]]
    if len(files) != 1:
        fail("android_check: '" + str(ctx.attr.package.label) + "' built " + str(len(files)) + " .apk/.aab files, want exactly one; point package at one APK or App Bundle")
    failures = android_aab_check_errors(ctx.attr.abis, ctx.attr.resources)
    if files[0].extension == "apk" and (len(ctx.attr.abis) > 0 or len(ctx.attr.resources) > 0):
        failures.append("android_check: platforms and resources apply to App Bundles only")
    if len(failures) > 0:
        fail("; ".join(failures))
    return []

_check_selection = rule(
    implementation = _check_selection_impl,
    doc = "Fails analysis when a package check names a bad package, ABI or resource.",
    attrs = {
        "package": attr.label(allow_files = True, mandatory = True, doc = "The APK or App Bundle to check."),
        "abis": attr.string_list(default = [], doc = "ABIs the bundle must package."),
        "resources": attr.string_list(default = [], doc = "type/name resources the bundle must resolve."),
    },
)

def android_check_selection(name, package, platforms = [], resources = [], target_compatible_with = None):
    """Declares the validation of an android_check without its test, for analysis-failure proofs."""
    _check_selection(
        name = name + "_selection",
        package = package,
        abis = _abis_for_platforms(platforms),
        resources = resources,
        tags = ["manual"],
        target_compatible_with = target_compatible_with,
        visibility = ["//visibility:private"],
    )

def _package_check_test_impl(ctx):
    packages = [file for file in ctx.files.package if file.extension in ["apk", "aab"]]
    if len(packages) != 1:
        fail("android_check: '" + str(ctx.attr.package.label) + "' built " + str(len(packages)) + " .apk/.aab files, want exactly one; point package at one APK or App Bundle")
    lines = [
        "arg=check",
        "path=" + runfiles_path(ctx.workspace_name, ctx.executable._bundletool.short_path),
        "path=" + runfiles_path(ctx.workspace_name, packages[0].short_path),
    ]
    for abi in ctx.attr.abis:
        lines.extend(["arg=--abi", "arg=" + abi])
    for resource in ctx.attr.resources:
        lines.extend(["arg=--resource", "arg=" + resource])
    runfiles = [
        ctx.runfiles(files = [packages[0], ctx.executable._bundletool]),
        ctx.attr._bundletool[DefaultInfo].default_runfiles,
    ]
    return [runtime_launcher(ctx, "android_ops", lines, runfiles)]

_package_check_test = rule(
    implementation = _package_check_test_impl,
    doc = "Tests that the package is an unsigned APK or a valid App Bundle.",
    test = True,
    attrs = {
        "abis": attr.string_list(default = [], doc = "ABIs the bundle must package."),
        "package": attr.label(allow_files = True, mandatory = True, doc = "The APK or App Bundle to check."),
        "resources": attr.string_list(default = [], doc = "type/name resources the bundle must resolve."),
        "selection": attr.label(doc = "Selection target that fails analysis on a rejected declaration."),
        "_bundletool": attr.label(default = _BUNDLETOOL, cfg = "target", executable = True, doc = "Pinned bundletool."),
    } | RUNTIME_LAUNCHER_ATTRS,
)

def android_check(name, package, platforms = [], resources = [], size = "small", tags = None, target_compatible_with = None, visibility = None):
    """Declares a test that the package is an unsigned APK or a valid App Bundle."""
    abis = _abis_for_platforms(platforms)
    android_check_selection(
        name = name,
        package = package,
        platforms = platforms,
        resources = resources,
        target_compatible_with = target_compatible_with,
    )
    _package_check_test(
        name = name,
        abis = abis,
        package = package,
        resources = resources,
        selection = ":" + name + "_selection",
        size = size,
        tags = tags,
        target_compatible_with = target_compatible_with,
        visibility = visibility,
    )

def _apk_set_impl(ctx):
    aabs = [file for file in ctx.files.aab if file.extension == "aab"]
    specs = [file for file in ctx.files.device_spec if file.extension == "json"]
    failures = android_apk_set_errors(str(ctx.label), len(aabs), len(specs))
    if len(failures) > 0:
        fail("; ".join(failures))
    out_dir = ctx.actions.declare_directory(ctx.label.name + "_apks")
    apks = ctx.actions.declare_file(ctx.label.name + ".apks")
    bundletool = ctx.attr._bundletool[DefaultInfo].files_to_run
    aapt2 = ctx.toolchains[SDK_TOOLCHAIN_TYPE].android_sdk_info.aapt2
    java = ctx.attr._java_runtime[java_common.JavaRuntimeInfo]
    ctx.actions.run(
        executable = ctx.executable._dx,
        arguments = [
            "android_ops",
            "apk-set",
            bundletool.executable.path,
            aapt2.executable.path,
            aabs[0].path,
            specs[0].path,
            ctx.file._keystore.path,
            apks.path,
            out_dir.path,
        ],
        inputs = depset([aabs[0], specs[0], ctx.file._keystore], transitive = [ctx.attr._java_runtime[DefaultInfo].files]),
        outputs = [apks, out_dir],
        tools = [bundletool, aapt2],
        env = {"JAVA_HOME": java.java_home},
        mnemonic = "DxApkSet",
        resource_set = dx_heavy_resources,
        progress_message = "Building APK set %{label}",
    )
    return [
        DefaultInfo(files = depset([out_dir])),
        DxApkSetInfo(apks_dir = out_dir, apks = apks, device_spec = specs[0]),
        OutputGroupInfo(apks = depset([apks])),
    ]

_apk_set = rule(
    implementation = _apk_set_impl,
    doc = "Builds the debug-signed split APKs that one App Bundle installs on one device spec.",
    attrs = {
        "aab": attr.label(allow_files = True, mandatory = True, doc = "Target that builds the App Bundle."),
        "device_spec": attr.label(allow_files = True, mandatory = True, doc = "bundletool device spec JSON."),
        "_bundletool": attr.label(default = _BUNDLETOOL, executable = True, cfg = "exec", doc = "Pinned bundletool."),
        "_java_runtime": attr.label(default = _JAVA_RUNTIME, cfg = "exec", providers = [java_common.JavaRuntimeInfo]),
        "_keystore": attr.label(default = _DEBUG_KEYSTORE, allow_single_file = True, doc = "Public rules_android debug keystore; debug installs only."),
        "_dx": attr.label(default = _DX, executable = True, cfg = "exec", doc = "dx, whose android_ops subcommand builds the APK set."),
    },
    toolchains = [SDK_TOOLCHAIN_TYPE],
)

def android_apk_set(name, aab, device_spec, target_compatible_with = [], **kwargs):
    """Builds the debug-signed split APKs that one App Bundle installs on one device spec."""
    _apk_set(
        name = name,
        aab = aab,
        device_spec = device_spec,
        target_compatible_with = target_compatible_with + SDK_COMPATIBLE_WITH,
        **kwargs,
    )
