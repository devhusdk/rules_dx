"""Platform names and platform_select."""

load("//platforms/private:names.bzl", _OS_NAMES = "OS_NAMES", _PLATFORMS = "PLATFORMS")
load("//platforms/private:select.bzl", _platform_select = "platform_select")

PLATFORM_NAMES = sorted(_PLATFORMS)
OS_NAMES = _OS_NAMES
platform_select = _platform_select
