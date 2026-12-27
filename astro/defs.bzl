"""Public Astro API."""

load(
    "//astro/private:defs.bzl",
    _astro_build = "astro_build",
    _astro_library = "astro_library",
    _astro_test = "astro_test",
)
load("//tools/docs/components:defs.bzl", _astro_docs = "astro_docs")

astro_library = _astro_library
astro_build = _astro_build
astro_test = _astro_test
astro_docs = _astro_docs
