"""sql_library ownership and dialect proofs."""

load("//core:owns_class_test.bzl", "owns_class_test")
load("//core/private/testing:defs.bzl", "expect_equal", "starlark_test")
load("//sql/private:providers.bzl", "sql_dialect_error")

owns_sql_class_test = owns_class_test("sql", ["schema.sql"])

def dialect_unit_tests(name):
    """Declares unit tests of the dialect suffix check."""
    starlark_test(name = name, mode = "unit", checks = [
        expect_equal("a suffix sqlfluff cannot read is not a dialect suffix", sql_dialect_error(["a.n1ql.sql", "b.tsql.sql"], "postgresql"), None),
        expect_equal("a mapped suffix must match the dialect", sql_dialect_error(["a.transactsql.sql"], "postgresql"), "a.transactsql.sql has the transactsql dialect suffix but dialect = postgresql"),
    ])
