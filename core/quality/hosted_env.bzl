"""The environment of the JVM host, the one quality_exec gives a spawned tool."""

visibility("//core/quality")

HOSTED_ENV = {
    "LANG": "C.UTF-8",
    "PYTHONHASHSEED": "0",
    "SOURCE_DATE_EPOCH": "315532800",
    "TZ": "UTC",
}
