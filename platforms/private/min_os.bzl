"""The min_os dict of a target: the oldest version of each OS it runs on."""

load("//core/modules:platforms.bzl", "MIN_OS_FLOOR", "MIN_OS_LOWEST")

visibility(["//android/private/packaging", "//apple/private/bundle", "//core/...", "//platforms/..."])

def _numbers(os, version):
    """Returns the numbers of a version, or [] when it is not a version of os. 17, 17.0 and 17.0.0 give the same numbers."""
    parts = version.split(".") if type(version) == "string" else [""]
    if not all([part.isdigit() for part in parts]) or len(parts) > (1 if os == "android" else 3):
        return []
    numbers = [int(part) for part in parts]
    if os == "android":
        return numbers
    numbers += [0] * (2 - len(numbers))
    return numbers[:2] if numbers[2:] == [0] else numbers

def min_os_below(os, version, other):
    """Returns whether one version of os is older than another."""
    return _numbers(os, version) < _numbers(os, other)

def min_os_error(min_os, oses = sorted(MIN_OS_FLOOR)):
    """Returns why a min_os dict is invalid for a rule that takes these OS names, or "" when it is valid."""
    if type(min_os) != "dict":
        return "min_os takes a dict of OS names to versions, not a " + type(min_os)
    for os, version in min_os.items():
        if os not in oses:
            return "min_os names {}: use {}".format(os, " or ".join(oses))
        if not _numbers(os, version):
            return "min_os {} {} is not a version string such as {}".format(os, repr(version), repr(MIN_OS_FLOOR[os]))
        if min_os_below(os, version, MIN_OS_LOWEST[os]):
            return "min_os {} {} is below {}".format(os, version, MIN_OS_LOWEST[os])
    return ""

def min_os_value(os, version):
    """Returns the value a build setting takes for a version. Bazel tells 17 and 17.0 apart, so each version has one spelling, and Android's default is 0, the default of its setting."""
    if os == "android":
        return 0 if _numbers(os, version) == _numbers(os, MIN_OS_FLOOR[os]) else int(version)
    return ".".join([str(number) for number in _numbers(os, version)])

def min_os_kwargs(min_os):
    """Returns the forwarder kwargs that carry the min_os dict of a wrapper."""
    if not min_os:
        return {}
    error = min_os_error(min_os)
    if error:
        fail(error)
    return {"min_os": min_os}
