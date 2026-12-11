"""Archive pins of the deploy tools."""

load("//core/private/pins:dx_deploy.bzl", "DATA")

visibility(["//deploy/..."])

ARCHIVES = DATA["archives"]
