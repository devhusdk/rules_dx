"""Public JavaScript module extensions."""

load("@aspect_rules_js//npm:extensions.bzl", _npm = "npm", _pnpm = "pnpm")
load("//javascript/private:dev_hub.bzl", _dev_hub = "dx_dev_hub")

javascript_dev_hub = _dev_hub
npm = _npm
pnpm = _pnpm
