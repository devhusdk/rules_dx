"""Analysis tests for an ordinary rules_cc toolchain supplied by the user."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/private/testing:defs.bzl", "starlark_test", "target_test")
load("//core/private/testing:providers.bzl", "DxSubjectInfo")

def _expected(subject, compiler, target, family, driver, abi, coverage, syntax_only):
    return """subject //cc/tests/fixtures/external_toolchain:{subject}
field cc.abi={abi}
field cc.builtin_includes=
field cc.compiler={compiler}
field cc.coverage={coverage}
field cc.driver={driver}
field cc.family={family}
field cc.libc=fake
field cc.syntax_only={syntax_only}
field cc.sysroot=None
field cc.target={target}
aspect_field aspect_seen=True
aspect_field field_count=10
aspect_field has_subject=True
aspect_field subject_label=//cc/tests/fixtures/external_toolchain:{subject}
aspect_field transitive_count=0""".format(
        abi = abi,
        subject = subject,
        compiler = compiler,
        coverage = coverage,
        driver = driver,
        family = family,
        syntax_only = syntax_only,
        target = target,
    )

def _flag_wins_impl(env, target):
    asserts.equals(env, "icx", target[DxSubjectInfo].fields["cc.compiler"], "the target's extra_toolchains beat --extra_toolchains")

# gcc_subject registers the gcc toolchain itself; the icx one passed on the command line must still win.
_flag_wins_test = target_test(
    _flag_wins_impl,
    config_settings = {"//command_line_option:extra_toolchains": [str(Label("//cc/tests/fixtures/external_toolchain:icx_toolchain"))]},
)

def external_toolchain_tests(name):
    """Pins how --extra_toolchains cc toolchains are reported."""
    for subject, compiler, family, driver, abi, coverage, syntax_only in [
        ("gcc_subject", "gcc", "gcc", "gnu", "itanium", "gcov", "-fsyntax-only"),
        ("gcc_flag_subject", "gcc", "gcc", "gnu", "itanium", "gcov", "-fsyntax-only"),
        ("icx_subject", "icx", "unknown", "unknown", "unknown", "", ""),
    ]:
        starlark_test(
            name = name + "_" + subject,
            mode = "analysis",
            subjects = [":" + subject],
            expected_observations = _expected(subject, compiler, "fake-%s-linux-gnu" % compiler, family, driver, abi, coverage, syntax_only),
        )
    _flag_wins_test(name = name + "_flag_wins", size = "small", target_under_test = ":gcc_subject")
