"""SQL source ownership for dx quality."""

load("//core:wrapper.bzl", "dx_declare_checked")
load("//sql/private/quality:checks.bzl", "SQL_CHECKS")
load(":library.bzl", _sql_library = "sql_library")

visibility(["//sql"])

def sql_library(name, **kwargs):
    """Owns the SQL files of one package for dx quality."""
    dx_declare_checked(_sql_library, name = name, checks = SQL_CHECKS, **kwargs)
