"""Validation of the Android packaging attributes."""

load("//android/private/platforms:defs.bzl", "api_floor")
load(":repos.bzl", "abi_errors", "app_id_errors")

visibility(["//android/tests"])

def min_os_errors(min_os):
    """Returns one error string per rejected min_os entry."""
    errors = ["android_apk: min_os names '" + os + "': want android" for os in min_os if os != "android"]
    level = min_os.get("android")
    if level == None:
        return errors
    if not level.isdigit():
        errors.append("android_apk: min_os '" + level + "' is not an Android API level")
    elif int(level) < api_floor():
        errors.append("android_apk: min_os " + level + " is below " + str(api_floor()))
    return errors

def android_apk_errors(apk_name, app_id, abis, min_os, version_code):
    """Returns one error string per rejected application package selection."""
    errors = []
    if apk_name == "":
        errors.append("android_apk: name must not be empty")
    errors.extend(app_id_errors(app_id))
    errors.extend(abi_errors(abis))
    if len(abis) == 0:
        errors.append("android_apk: platforms must name at least one ABI")
    errors.extend(min_os_errors(min_os))
    if version_code <= 0:
        errors.append("android_apk: version_code " + str(version_code) + " must be positive")
    return errors

def android_apk_manifest_errors(app_id, min_os, version_code, activity):
    """Returns one error string per rejected generated-manifest selection."""
    errors = list(app_id_errors(app_id))
    errors.extend(min_os_errors(min_os))
    if version_code <= 0:
        errors.append("android_apk: version_code " + str(version_code) + " must be positive")
    if activity == "":
        errors.append("android_apk: activity must not be empty")
    return errors

KNOWN_SCHEMES = ["v1", "v2", "v3", "v4"]

def android_release_sign_errors(schemes, min_sdk):
    """Returns one error string per rejected release signing selection."""
    errors = []
    if len(schemes) == 0:
        errors.append("android_sign: schemes must name at least one signature scheme")
    for scheme in schemes:
        if scheme not in KNOWN_SCHEMES:
            errors.append("android_sign: scheme '" + scheme + "' is unknown: want " + ", ".join(KNOWN_SCHEMES))
    if len(schemes) != len(dict([(scheme, True) for scheme in schemes])):
        errors.append("android_sign: schemes holds duplicates")
    if "v4" in schemes and "v2" not in schemes and "v3" not in schemes:
        errors.append("android_sign: scheme v4 needs v2 or v3")
    if min_sdk != 0 and min_sdk < api_floor():
        errors.append("android_sign: min_sdk " + str(min_sdk) + " is below " + str(api_floor()))
    return errors

def android_aab_check_errors(abis, resources):
    """Returns one error string per rejected App Bundle check selection."""
    errors = ["android_check: " + e.removeprefix("android_apk: ") for e in abi_errors(abis)]
    for resource in resources:
        parts = resource.split("/")
        if len(parts) != 2 or parts[0] == "" or parts[1] == "":
            errors.append("android_check: resource '" + resource + "' must be type/name")
    return errors

def android_apk_set_errors(label, aab_count, spec_count):
    """Returns one error string per rejected APK set selection."""
    errors = []
    if aab_count != 1:
        errors.append("android_apk_set: '" + label + "' aab built " + str(aab_count) + " aab files, want exactly one")
    if spec_count != 1:
        errors.append("android_apk_set: '" + label + "' device_spec names " + str(spec_count) + " json files, want exactly one")
    return errors
