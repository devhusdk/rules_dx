"""Qualified upstream SDK selection for Rust Android application packaging."""

load("//core:platform.bzl", "PLATFORM_LABELS")

visibility(["//android/tests"])

ABI_PLATFORMS = {
    "arm64-v8a": str(PLATFORM_LABELS["android_arm64"]),
    "x86_64": str(PLATFORM_LABELS["android_x86_64"]),
}

def abi_errors(abis):
    """Returns one error string per unknown APK ABI name."""
    errors = []
    for abi in abis:
        if abi not in ABI_PLATFORMS:
            errors.append("android_rust_apk: abi '" + abi + "' is unknown: want " + ", ".join(ABI_PLATFORMS))
    if len(abis) != len(dict([(abi, True) for abi in abis])):
        errors.append("android_rust_apk: platforms holds duplicates")
    return errors

def app_id_errors(app_id):
    """Returns one error string when the application ID is not a dotted Java package."""
    parts = app_id.split(".")
    if len(parts) < 2:
        return ["android_rust_apk: app_id '" + app_id + "' needs at least two dot-separated parts"]
    errors = []
    for part in parts:
        if part == "":
            errors.append("android_rust_apk: app_id '" + app_id + "' holds an empty part")
            continue
        first = part[0]
        if not (first.isalpha() or first == "_"):
            errors.append("android_rust_apk: app_id part '" + part + "' must start with a letter")
        for index in range(len(part)):
            character = part[index]
            if not (character.isalnum() or character == "_"):
                errors.append("android_rust_apk: app_id part '" + part + "' holds '" + character + "'")
                break
    return errors

def manifest_lib_name(apk_name):
    """Returns the native library name the packaged APK loads."""
    return apk_name + "_bin"

def abi_platforms(abis):
    """Returns the Android platform labels for APK ABI names in order."""
    return [ABI_PLATFORMS[abi] for abi in abis]
