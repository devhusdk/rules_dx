"""SQL source ownership for dx quality."""

load(":library.bzl", _sql_library = "sql_library")

visibility(["//sql"])

def sql_library(name, **kwargs):
    """Owns the SQL files of one package for dx quality."""
    _sql_library(name = name, **kwargs)
