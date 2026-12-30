"""Public JavaScript module extensions."""

load("@aspect_rules_js//npm:extensions.bzl", _npm = "npm", _pnpm = "pnpm")
load("//javascript/private/deno:lock.bzl", _deno = "deno")

npm = _npm
pnpm = _pnpm
deno = _deno
