"""Validation of the Apple bundle attributes."""

load("//apple/private/provisioning:validate.bzl", "provisioning_version_below", "provisioning_version_is_dotted")
load("//core:entry.bzl", "dx_rejection")
load("//core/modules:platforms.bzl", "MIN_OS_FLOOR")
load("//platforms/private:min_os.bzl", "min_os_error", "min_os_value")

visibility(["//apple/private/ios", "//apple/private/macos", "//apple/private/signing", "//apple/tests"])

_ID_CHARS = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_"

def bundle_id_errors(kind, bundle_id):
    """Returns one error string when the bundle identifier leaves reverse-DNS."""
    if bundle_id == "":
        return [kind + ": bundle_id must not be empty"]
    parts = bundle_id.split(".")
    if len(parts) < 2:
        return [kind + ": bundle_id '" + bundle_id + "' is not reverse-DNS: want like 'com.example.app'"]
    for part in parts:
        if part == "":
            return [kind + ": bundle_id '" + bundle_id + "' is not reverse-DNS: want like 'com.example.app'"]
        for char in part.elems():
            if char not in _ID_CHARS:
                return [kind + ": bundle_id '" + bundle_id + "' uses '" + char + "': want letters, digits, '-', '_', '.'"]
    return []

def bundle_version_errors(kind, version):
    """Returns one error string when the bundle version leaves dotted digits."""
    if version == "":
        return [kind + ": bundle version must not be empty"]
    if not provisioning_version_is_dotted(version):
        return [kind + ": bundle version '" + version + "' is not a dotted version"]
    return []

def min_os_version(os, min_os):
    """Returns the version of os a target builds for: its min_os entry, or the floor when it has none or one that is not a version."""
    return min_os_value(os, min_os.get(os, "")) or MIN_OS_FLOOR[os]

def min_os_rejection(kind, name, min_os):
    """Returns the rejection for a min_os that is not a dict, or None."""
    return dx_rejection(kind, name, "is invalid: " + min_os_error(min_os) + ".") if type(min_os) != "dict" else None

def require_min_os_version(kind, name, os, min_os):
    """Returns min_os_version, and fails in the macro of the target when min_os is not a dict."""
    rejection = min_os_rejection(kind, name, min_os)
    if rejection != None:
        fail(rejection)
    return min_os_version(os, min_os)

def min_os_errors(kind, os, min_os):
    """Returns the error of a rejected min_os dict as a list."""
    error = min_os_error(min_os, [os])
    return ["{}: {}".format(kind, error)] if error else []

def sdk_errors(kind, os, min_os, sdk, xcode):
    """Returns the error of a target that needs a newer OS version than the SDK of its Xcode builds for, as a list."""
    if provisioning_version_below(sdk, min_os):
        return ["{}: min_os {} {} is newer than the SDK {} of Xcode {}".format(kind, os, min_os, sdk, xcode)]
    return []
