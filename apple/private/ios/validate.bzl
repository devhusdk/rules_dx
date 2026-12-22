"""Validation of the iOS attributes."""

load("//apple/private/provisioning:defs.bzl", _XCODE_LINEAGE = "XCODE_LINEAGE", _ceiling_for = "ceiling_for", _deployment_floor = "deployment_floor")
load("//apple/private/provisioning:validate.bzl", "provisioning_version_below", "provisioning_version_is_dotted")
load("//core:platform.bzl", "PLATFORM_LABELS")

visibility(["//apple/tests"])

IOS_PLATFORM_NAMES = {
    "device/arm64": "ios_arm64",
    "simulator/arm64": "ios_sim_arm64",
    "simulator/x86_64": "ios_sim_x86_64",
}

IOS_PLATFORMS = {slice: PLATFORM_LABELS[name] for slice, name in IOS_PLATFORM_NAMES.items()}

_DEVICE_ENV = "device"

_DEVICE_ARCH = "arm64"

_SIMULATOR_ARCHES = ["arm64", "x86_64"]

_ENVIRONMENTS = {
    "device": struct(
        arches = [_DEVICE_ARCH],
        sdk = "iphoneos",
    ),
    "simulator": struct(
        arches = _SIMULATOR_ARCHES,
        sdk = "iphonesimulator",
    ),
}

def ios_environments():
    """Returns the supported iOS library environment names."""
    return sorted(_ENVIRONMENTS.keys())

def ios_arches(environment):
    """Returns the supported architectures for one environment."""
    return list(_ENVIRONMENTS[environment].arches) if environment in _ENVIRONMENTS else []

def ios_sdk_for(environment):
    """Returns the SDK identity for one environment, or empty."""
    return _ENVIRONMENTS[environment].sdk if environment in _ENVIRONMENTS else ""

def ios_environment_errors(environment):
    """Returns one error string when the library environment leaves the set."""
    if environment == "":
        return ["apple_ios: select one environment: want " + ", ".join(ios_environments())]
    if environment not in _ENVIRONMENTS:
        return ["apple_ios: unknown environment '" + environment + "': want " + ", ".join(ios_environments())]
    return []

def ios_arch_errors(environment, arch):
    """Returns one error string per rejected environment and arch pairing."""
    if environment not in _ENVIRONMENTS:
        return []
    if arch == "":
        return ["apple_ios: select one arch for '" + environment + "': want " + ", ".join(ios_arches(environment))]
    if arch in _ENVIRONMENTS[environment].arches:
        return []
    if environment == _DEVICE_ENV:
        return ["apple_ios: device builds need arch 'arm64'; '" + arch + "' runs on the simulator"]
    return ["apple_ios: arch '" + arch + "' is outside " + environment + ": want " + ", ".join(ios_arches(environment))]

def ios_xcode_errors(version):
    """Returns one error string when the Xcode version leaves the lineage."""
    if version == "":
        return []
    if not provisioning_version_is_dotted(version):
        return ["apple_ios: xcode_version '" + version + "' is not a dotted version"]
    if not version.startswith(_XCODE_LINEAGE):
        return ["apple_ios: xcode '" + version + "' is outside " + _XCODE_LINEAGE.rstrip(".")]
    return []

def ios_deployment_errors(environment, deployment):
    """Returns one error string per rejected deployment target selection."""
    if deployment == "":
        return []
    if not provisioning_version_is_dotted(deployment):
        return ["apple_ios: deployment_target '" + deployment + "' is not a dotted version"]
    sdk = ios_sdk_for(environment)
    floor = _deployment_floor(sdk) if sdk != "" else ""
    errors = []
    if floor != "" and provisioning_version_below(deployment, floor):
        errors.append("apple_ios: deployment_target '" + deployment + "' is below " + floor)
    ceiling = _ceiling_for(sdk)
    if ceiling != "" and provisioning_version_below(ceiling, deployment):
        errors.append("apple_ios: deployment_target '" + deployment + "' is above the Xcode 16 '" + sdk + "' ceiling " + ceiling)
    return errors
