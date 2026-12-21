"""Archive pins of the deploy tools."""

load("//core/pins:dx_deploy.bzl", "DATA")

visibility(["//deploy/..."])

ARCHIVES = DATA["archives"]
