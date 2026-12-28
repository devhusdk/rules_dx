"""Archive pins of the deploy tools."""

load("@dx_pins_data//:dx_deploy.bzl", "DATA")

visibility(["//deploy/..."])

ARCHIVES = DATA["archives"]
