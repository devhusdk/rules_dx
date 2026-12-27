"""Public core module extensions."""

load("//cli/prebuilt:extension.bzl", _dx_prebuilt = "dx_prebuilt")
load("//cli/prebuilt:gazelle.bzl", _dx_gazelle = "dx_gazelle")
load("//core/private:licenses_extension.bzl", _dx_licenses = "dx_licenses")
load("//core/quality:workspace_extension.bzl", _dx = "dx")

dx = _dx
dx_gazelle = _dx_gazelle
dx_licenses = _dx_licenses
dx_prebuilt = _dx_prebuilt
