"""SQL dialects, their sqlfluff names, the dialect provider and the suffix check for dx quality."""

visibility(["//core/quality", "//sql/private/quality", "//sql/tests"])

SQLFLUFF_DIALECTS = {
    "athena": "athena",
    "bigquery": "bigquery",
    "clickhouse": "clickhouse",
    "databricks": "databricks",
    "db2": "db2",
    "doris": "doris",
    "duckdb": "duckdb",
    "exasol": "exasol",
    "flink": "flink",
    "greenplum": "greenplum",
    "hive": "hive",
    "impala": "impala",
    "mariadb": "mariadb",
    "materialize": "materialize",
    "mysql": "mysql",
    "plsql": "oracle",
    "postgresql": "postgres",
    "redshift": "redshift",
    "snowflake": "snowflake",
    "soql": "soql",
    "spark": "sparksql",
    "sqlite": "sqlite",
    "starrocks": "starrocks",
    "teradata": "teradata",
    "transactsql": "tsql",
    "trino": "trino",
    "vertica": "vertica",
}

SQL_DIALECTS = sorted(SQLFLUFF_DIALECTS.keys())

SqlDialectInfo = provider(
    doc = "The SQL dialect every source of one sql_library is formatted as.",
    fields = {"dialect": "A name from SQL_DIALECTS."},
)

def sql_dialect_error(basenames, dialect):
    """Returns the message for the first file whose dialect suffix differs from dialect, or None."""
    for basename in basenames:
        parts = basename.split(".")
        if len(parts) < 3 or parts[-1] != "sql":
            continue
        suffix = parts[-2]
        if suffix in SQL_DIALECTS and suffix != dialect:
            return "%s has the %s dialect suffix but dialect = %s" % (basename, suffix, dialect)
    return None
