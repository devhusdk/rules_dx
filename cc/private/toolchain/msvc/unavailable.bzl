"""Error text for the MSVC unsupported-platform guard."""

visibility(["//cc/tests", "//python/tests/fixtures/native_ext", "//tools/docs/support_matrix"])

REASON = "Microsoft cl.exe runs on and builds for Windows x86_64 and Windows arm64 only"

UNSUPPORTED = "--@rules_dx//cc:compiler=msvc has no MSVC toolchain for this exec and target platform. Reason: " + REASON + ". Drop the flag to use LLVM."
