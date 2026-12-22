"""The Android APIs a JVM library compiles against when it builds for Android."""

load("@dx_platforms//:host.bzl", "HOST")
load("@rules_java//java:defs.bzl", "JavaInfo", "java_common")
load("//android/private/sdk:repos.bzl", "SDK_HOSTS")
load("//core:cells.bzl", "unsupported_constraint")
load("//java/private/quality:jvm_info.bzl", "JvmAndroidSdkInfo")

visibility(["//android/private/library"])

_SDK_TOOLCHAIN_TYPE = "@rules_android//toolchains/android_sdk:toolchain_type"

SDK_HOST_COMPATIBLE_WITH = [] if HOST in SDK_HOSTS else [Label("@platforms//:incompatible"), unsupported_constraint("android")]

def _android_sdk_api_impl(ctx):
    android_jar = ctx.toolchains[_SDK_TOOLCHAIN_TYPE].android_sdk_info.android_jar
    return [
        DefaultInfo(files = depset([android_jar])),
        JavaInfo(output_jar = android_jar, compile_jar = android_jar, neverlink = True),
        JvmAndroidSdkInfo(jars = depset([android_jar])),
        ctx.attr.bootclasspath[java_common.BootClassPathInfo],
    ]

android_sdk_api = rule(
    implementation = _android_sdk_api_impl,
    doc = "Provides the android.jar of the resolved Android SDK as a compile-only dependency and as the bootclasspath of javac.",
    attrs = {
        "bootclasspath": attr.label(
            doc = "The system modules made from the Android SDK.",
            mandatory = True,
            providers = [java_common.BootClassPathInfo],
        ),
        "neverlink": attr.bool(
            doc = "Tells the dexing aspect of rules_android that an APK does not package the jar.",
            default = True,
        ),
    },
    provides = [JavaInfo, JvmAndroidSdkInfo, java_common.BootClassPathInfo],
    toolchains = [_SDK_TOOLCHAIN_TYPE],
)
