"""Validation of the Apple provisioning attributes."""

visibility(["//apple/private/bundle", "//apple/private/ios", "//apple/private/macos"])

XCODE_LINEAGE = "16."

def _numbers(version):
    parts = version.split(".")
    return [int(part) for part in parts] if all([part.isdigit() for part in parts]) else []

def provisioning_version_is_dotted(version):
    """Returns whether one version is digits separated by dots."""
    return len(_numbers(version)) > 0

def provisioning_version_below(version, minimum):
    """Returns whether one dotted version sorts below another."""
    left = _numbers(version)
    right = _numbers(minimum)
    if len(left) == 0 or len(right) == 0:
        return False
    width = max(len(left), len(right))
    for index in range(width):
        first = left[index] if index < len(left) else 0
        second = right[index] if index < len(right) else 0
        if first != second:
            return first < second
    return False
