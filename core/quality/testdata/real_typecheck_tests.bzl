"""Real typecheck and Rust lint aspect evidence tests."""

load("//core/testing:defs.bzl", "starlark_test")

visibility("private")

EXPECTED_TYPECHECK_OBSERVATIONS = """subject //core/quality/testdata:fixture_real_python_no_typecheck_subject
field dx_count=0
field dx_results=(none)
field has_quality_sources=True
field label=//core/quality/testdata:fixture_real_python_no_typecheck
subject //core/quality/testdata:fixture_real_python_typecheck_subject
field dx_count=1
field dx_results=fixture_real_python-real-typecheck-py.pb
field has_quality_sources=True
field label=//core/quality/testdata:fixture_real_python
subject //core/quality/testdata:fixture_real_rust_test_crate_typecheck_subject
field dx_count=1
field dx_results=fake_format_test-real-typecheck-rust.pb
field has_quality_sources=True
field label=//core/quality/testdata:fake_format_test
subject //core/quality/testdata:fixture_real_rust_typecheck_clean_subject
field dx_count=1
field dx_results=fixture_real_rust_typecheck_clean-real-typecheck-rust.pb
field has_quality_sources=True
field label=//core/quality/testdata:fixture_real_rust_typecheck_clean
subject //core/quality/testdata:fixture_real_rust_typecheck_no_typecheck_subject
field dx_count=0
field dx_results=(none)
field has_quality_sources=True
field label=//core/quality/testdata:fixture_real_rust_typecheck_no_typecheck
subject //core/quality/testdata:fixture_real_starlark_typecheck_subject
field dx_count=0
field dx_results=(none)
field has_quality_sources=True
field label=//core/quality/testdata:fixture_real_starlark"""

def real_typecheck_fixture_tests(name, subjects):
    starlark_test(
        name = name,
        mode = "analysis",
        subjects = subjects,
        expected_observations = EXPECTED_TYPECHECK_OBSERVATIONS,
    )

EXPECTED_RUST_LINT_HARNESS_OBSERVATIONS = """subject //core/quality/testdata:fixture_real_rust_test_crate_lint_subject
field dx_count=1
field dx_results=fake_format_test-real-lint-rust.pb
field has_quality_sources=True
field label=//core/quality/testdata:fake_format_test"""

def real_rust_lint_harness_tests(name, subjects):
    starlark_test(
        name = name,
        mode = "analysis",
        subjects = subjects,
        expected_observations = EXPECTED_RUST_LINT_HARNESS_OBSERVATIONS,
    )
