"""Android resource libraries over the qualified upstream rule."""

load("@rules_android//rules:rules.bzl", "android_library")
load("//core:cells.bzl", "unsupported")
load(":sdk_api.bzl", "SDK_HOST_COMPATIBLE_WITH")

visibility(["//android", "//android/private/packaging", "//android/tests/...", "//flutter/tests/fixtures/flutter_app/android"])

SDK_COMPATIBLE_WITH = select({
    Label("//core/platforms:linux_arm64"): unsupported("android"),
    "//conditions:default": SDK_HOST_COMPATIBLE_WITH,
})

def android_resources(name, manifest, resource_files, custom_package = None, target_compatible_with = [], **kwargs):
    """Android resources and their R class, for Java and Kotlin libraries and an android_apk to depend on."""
    android_library(
        name = name,
        custom_package = custom_package,
        manifest = manifest,
        resource_files = resource_files,
        target_compatible_with = target_compatible_with + SDK_COMPATIBLE_WITH,
        **kwargs,
    )
