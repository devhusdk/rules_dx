"""JVM test coverage shared by the java, kotlin and scala wrappers."""

load("//core:wrapper.bzl", "dx_forwarded_run_environment")

visibility(["//kotlin/private", "//scala/private"])

DX_JVM_TEST_RUNNER = "com.google.testing.junit.runner.BazelTestRunner"

def dx_jvm_test_coverage(_ctx, upstream):
    """Collects the instrumented files and run environment of the upstream test."""
    if InstrumentedFilesInfo not in upstream:
        fail("upstream target has no InstrumentedFilesInfo: " + str(upstream.label))
    return struct(
        instrumented = upstream[InstrumentedFilesInfo],
        env = dx_forwarded_run_environment(upstream),
        runfiles = None,
    )
