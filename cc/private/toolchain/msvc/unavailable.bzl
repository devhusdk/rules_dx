"""Error text for the MSVC unsupported-platform guard."""

load("//core/platforms:limits.bzl", "LIMITS")

visibility(["//cc/tests", "//python/tests/fixtures/native_ext", "//tools/docs/support_matrix"])

REASON = LIMITS["cc_msvc"]["reason"]

UNSUPPORTED = "--@rules_dx//cc:compiler=msvc has no MSVC toolchain for this exec and target platform. Reason: " + REASON + ". Drop the flag to use LLVM."
