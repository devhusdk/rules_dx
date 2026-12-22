"""Shared Apple bundle checks for iOS and macOS rules."""

load("@rules_cc//cc/common:cc_common.bzl", "cc_common")
load("@rules_cc//cc/common:cc_info.bzl", "CcInfo")
load("//apple/private/xcode:version.bzl", "XCODE_VERSION", "version_matches")
load("//cc:defs.bzl", "cc_objc_library")
load("//core:resources.bzl", "dx_heavy_resources")
load(":validate.bzl", "sdk_errors")

visibility(["//apple/private/ios", "//apple/private/macos", "//apple/private/signing", "//apple/tests", "//flutter/private"])

NO_PATH = "/dx_no_path"

_COMPILED_RESOURCES = ["metal", "mlmodel", "mlpackage", "storyboard", "xcstrings", "xib"]

_GROUPED_RESOURCES = (".alticon", ".atlas", ".bundle", ".icon", ".lproj", ".mlpackage", ".scnassets", ".xcassets", ".xcdatamodel", ".xcdatamodeld", ".xcmappingmodel", ".xcstickers")

SIGNING_CERTIFICATE = str(Label("@rules_apple//apple/build_settings:signing_certificate_name"))

XCODE_CC = {
    str(Label("//cc:compiler")): "llvm",
    str(Label("//cc:target_compiler")): "",
}

_OBJC_WARNINGS = [
    "-Wnullability-completeness",
    "-Wnullable-to-nonnull-conversion",
    "-Wimplicit-retain-self",
    "-Wobjc-messaging-id",
    "-Wdeprecated-implementations",
]

def app_objc_library(name, **kwargs):
    """Declares the private objc_library an Apple bundle macro compiles its srcs in."""
    cc_objc_library(
        name = name,
        copts = _OBJC_WARNINGS,
        tags = ["manual"],
        visibility = ["//visibility:private"],
        **kwargs
    )

def display(label):
    """Returns a label as users write it in their own repository."""
    if label.repo_name == "":
        return "//{}:{}".format(label.package, label.name)
    return str(label)

def label_text(value):
    """Returns a label or None as a string."""
    return "" if value == None else str(value)

def library_archives(kind, target):
    """Returns the static archives a library target links, failing when it links none."""
    found = []
    for linker_input in target[CcInfo].linking_context.linker_inputs.to_list():
        for library in linker_input.libraries:
            archive = library.static_library or library.pic_static_library
            if archive != None:
                found.append(archive)
    if len(found) == 0:
        fail("{}: library {} links no static archive; pass a Rust static library".format(kind, display(target.label)))
    return found

def framework_binaries(cc_info):
    """Returns the dynamic framework binaries one CcInfo links."""
    binaries = []
    for linker_input in cc_info.linking_context.linker_inputs.to_list():
        for library in linker_input.libraries:
            if library.dynamic_library != None:
                binaries.append(library.dynamic_library)
    return binaries

def flat_resources(files):
    """Returns the sorted resource basenames copied into a bundle as is."""
    names = []
    for file in files:
        if file.extension in _COMPILED_RESOURCES:
            continue
        if any([part.endswith(_GROUPED_RESOURCES) for part in file.dirname.split("/")]):
            continue
        if file.basename not in names:
            names.append(file.basename)
    return sorted(names)

def any_xcode(ctx, kind, owner):
    """Returns the Xcode config and version Bazel resolved, failing when it resolved none."""
    xcode_config = ctx.attr._xcode_config[apple_common.XcodeVersionConfig]
    if xcode_config.xcode_version() == None:
        fail("{}: no Xcode resolved for this build; building the {} needs a macOS host with Xcode".format(kind, owner))
    return xcode_config, str(xcode_config.xcode_version())

def resolved_xcode(ctx, kind, owner):
    """Returns the Xcode config and version, failing when none or another one than the selected resolved."""
    xcode_config, xcode = any_xcode(ctx, kind, owner)
    if not version_matches(XCODE_VERSION, xcode):
        fail("{}: the {} builds with Xcode {} but Bazel resolved {}; pass --xcode_version={}".format(
            kind,
            owner,
            XCODE_VERSION,
            xcode,
            XCODE_VERSION,
        ))
    return xcode_config, xcode

def checked_sdk(kind, os, min_os, xcode_config, platform):
    """Returns the SDK version of one platform, failing when min_os is newer."""
    sdk = str(xcode_config.sdk_version_for_platform(platform))
    errors = sdk_errors(kind, os, min_os, sdk, str(xcode_config.xcode_version()))
    if errors:
        fail("; ".join(errors))
    return sdk

def run_cell_check(actions, dx, report, kind, cell, sdk, mach_o_platform, platform, platform_type, mnemonic, xcode_config, xcode, inputs, toolchain = None):
    """Checks that the Mach-O files of one cell are built for its platform, arch and oldest OS version, and writes report."""
    arch = cell.split("/")[1]
    min_os = str(xcode_config.minimum_os_for_platform_type(platform_type))
    sdk_version = checked_sdk(kind, str(platform_type), min_os, xcode_config, platform)
    args = actions.args()
    args.add("apple_ops")
    args.add("library-check")
    args.add(kind)
    args.add(report)
    args.add_all([
        cell,
        sdk,
        mach_o_platform,
        arch,
        min_os,
        xcode,
        sdk_version,
    ])
    args.add_all(inputs)
    env = {"PATH": NO_PATH}
    env.update(apple_common.apple_host_system_env(xcode_config))
    env.update(apple_common.target_apple_env(xcode_config, platform))
    actions.run(
        executable = dx,
        arguments = [args],
        inputs = inputs,
        outputs = [report],
        env = env,
        execution_requirements = xcode_config.execution_info(),
        mnemonic = mnemonic,
        resource_set = dx_heavy_resources,
        progress_message = "Checking the {} cell of %{{label}}".format(cell),
        toolchain = toolchain,
    )

def check_cell(ctx, kind, cell, sdk, mach_o_platform, platform, platform_type, mnemonic, xcode_config, xcode, inputs):
    """Runs the library check over one cell and returns its report."""
    report = ctx.actions.declare_file(ctx.label.name + ".txt")
    run_cell_check(ctx.actions, ctx.executable._dx, report, kind, cell, sdk, mach_o_platform, platform, platform_type, mnemonic, xcode_config, xcode, inputs)
    return report

def cell_providers(ctx, cc_infos, report):
    """Returns the providers that forward cc_infos and make every link of them run the check that writes report."""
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

def info_plist(package_type, extra = ""):
    """Returns the Info.plist of a bundle, with the extra keys after the shared ones."""
    return """<?xml version="1.0" encoding="UTF-8"?>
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
  <string>""" + package_type + """</string>
""" + extra + """</dict>
</plist>
"""

def _adhoc_signing_impl(_settings, _attr):
    return XCODE_CC | {SIGNING_CERTIFICATE: "-"}

adhoc_signing_transition = transition(
    implementation = _adhoc_signing_impl,
    inputs = [],
    outputs = XCODE_CC.keys() + [SIGNING_CERTIFICATE],
)
