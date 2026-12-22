"""Error text for the MSVC unsupported-platform guard."""

load("//core/platforms:limits.bzl", "LIMITS")

visibility(["//cc/tests", "//python/tests/fixtures/native_ext"])

UNSUPPORTED = "--@rules_dx//cc:compiler=msvc has no MSVC toolchain for this exec and target platform. Reason: " + LIMITS["cc_msvc"]["reason"] + ". Drop the flag to use LLVM."
