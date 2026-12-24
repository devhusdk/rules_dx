"""Public PHP API."""

load(
    "//php/private:defs.bzl",
    _php_bench = "php_bench",
    _php_binary = "php_binary",
    _php_library = "php_library",
    _php_test = "php_test",
)
load("//tools/docs/php:defs.bzl", _php_doc_shard = "php_doc_shard")

php_library = _php_library
php_binary = _php_binary
php_test = _php_test
php_bench = _php_bench
php_doc_shard = _php_doc_shard
