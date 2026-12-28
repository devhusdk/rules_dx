"""Unit tests for the shared deploy charset validators."""

load("//core:packaging.bzl", "only_chars")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load(":validate.bzl", "NAME_CHARS", "charset_error", "https_url_error", "parse_size_budget", "run_binary_arg", "size_budget_error", "suffix_error")

visibility("private")

def validate_unit_tests(name):
    """Declares unit tests for the shared deploy validators."""
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "only_chars accepts a value inside the charset",
                only_chars("v1.2.3-rc_1", NAME_CHARS),
                True,
            ),
            expect_equal(
                "only_chars rejects a char outside the charset",
                only_chars("v1;rm", NAME_CHARS),
                False,
            ),
            expect_equal(
                "only_chars accepts an empty value",
                only_chars("", NAME_CHARS),
                True,
            ),
            expect_equal("charset_error accepts a value inside the charset", charset_error("r", "name", "a-b", NAME_CHARS, "E", "C"), ""),
            expect_equal("charset_error rejects an empty value", charset_error("r", "name", "", NAME_CHARS, "E", "C"), "r: invalid name '': want E"),
            expect_equal("charset_error rejects a non-string value", charset_error("r", "name", 7, NAME_CHARS, "E", "C"), "r: invalid name '7': want E"),
            expect_equal("charset_error rejects a char outside the charset", charset_error("r", "name", "a;b", NAME_CHARS, "E", "C"), "r: invalid name 'a;b': want C"),
            expect_equal("https_url_error accepts an https URL", https_url_error("r", "url", "https://x", "E", "S"), ""),
            expect_equal("https_url_error rejects an empty value", https_url_error("r", "url", "", "E", "S"), "r: invalid url '': want E"),
            expect_equal("https_url_error rejects http", https_url_error("r", "url", "http://x", "E", "S"), "r: invalid url 'http://x': want S"),
            expect_equal("https_url_error accepts a port, path and query", https_url_error("r", "url", "https://x.example:8443/a/@b?c=d", "E", "S"), ""),
            expect_equal("https_url_error rejects a missing host", https_url_error("r", "url", "https://", "E", "S"), "r: invalid url 'https://': want a host after https://"),
            expect_equal("https_url_error rejects an empty host before a path", https_url_error("r", "url", "https:///x", "E", "S"), "r: invalid url 'https:///x': want a host after https://"),
            expect_equal("https_url_error rejects a host that starts with a dash", https_url_error("r", "url", "https://-x", "E", "S"), "r: invalid url 'https://-x': want a host after https://"),
            expect_equal("https_url_error rejects credentials without echoing them", https_url_error("r", "url", "https://bot:hunter2@x/y", "E", "S"), "r: invalid url: want no user or password in the URL"),
            expect_equal("https_url_error rejects a space", https_url_error("r", "url", "https://x/a b", "E", "S"), "r: invalid url 'https://x/a b': want only URL characters, no spaces or quotes"),
            expect_equal("https_url_error rejects a newline", https_url_error("r", "url", "https://x/\nregistry=y", "E", "S") != "", True),
            expect_equal("https_url_error rejects a quote", https_url_error("r", "url", "https://x/\"", "E", "S") != "", True),
            expect_equal("suffix_error accepts the suffix", suffix_error("r", "file", "a.whl", ".whl", "E", "S"), ""),
            expect_equal("suffix_error rejects an empty value", suffix_error("r", "file", "", ".whl", "E", "S"), "r: invalid file '': want E"),
            expect_equal("suffix_error rejects another suffix", suffix_error("r", "file", "a.zip", ".whl", "E", "S"), "r: invalid file 'a.zip': want S"),
            expect_equal("run_binary_arg quotes a plain value", run_binary_arg("dx"), "'dx'"),
            expect_equal("run_binary_arg escapes a single quote", run_binary_arg("O'Neil"), "'O'\\''Neil'"),
            expect_equal("run_binary_arg doubles dollars", run_binary_arg("a$HOME"), "'a$$HOME'"),
            expect_equal("run_binary_arg keeps backticks inside quotes", run_binary_arg("`id`"), "'`id`'"),
            expect_equal("run_binary_arg keeps double quotes inside quotes", run_binary_arg("\"x\""), "'\"x\"'"),
            expect_equal("run_binary_arg quotes the empty string", run_binary_arg(""), "''"),
            expect_equal("size_budget_error accepts no budget", size_budget_error(""), ""),
            expect_equal("size_budget_error accepts a megabyte budget", size_budget_error("25MB"), ""),
            expect_equal("size_budget_error accepts a plain byte budget", size_budget_error("512B"), ""),
            expect_equal(
                "size_budget_error rejects a missing unit",
                size_budget_error("25"),
                "size_budget '25': want a positive whole number and a unit, " +
                "for example '25MB' (B, KB, MB or GB, decimal)",
            ),
            expect_equal(
                "size_budget_error rejects zero",
                size_budget_error("0MB"),
                "size_budget '0MB': want a positive whole number and a unit, " +
                "for example '25MB' (B, KB, MB or GB, decimal)",
            ),
            expect_equal(
                "size_budget_error rejects a fraction",
                size_budget_error("1.5MB") != "",
                True,
            ),
            expect_equal("parse_size_budget reads megabytes as decimal", parse_size_budget("25MB"), 25000000),
            expect_equal("parse_size_budget reads gigabytes", parse_size_budget("2GB"), 2000000000),
            expect_equal("parse_size_budget reads kilobytes", parse_size_budget("3KB"), 3000),
            expect_equal("parse_size_budget reads bytes", parse_size_budget("7B"), 7),
            expect_equal("parse_size_budget gives 0 for no budget", parse_size_budget(""), 0),
        ],
    )
