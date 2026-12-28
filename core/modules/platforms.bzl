"""The platform table of platforms/platforms.json, with the constraints of each platform."""

load("@dx_langs//:platform_table.bzl", "TABLE")

visibility("public")

def _constraints(row):
    constraints = TABLE["os"][row["os"]]
    cpu = TABLE["cpu"][row["cpu"]]
    return constraints + ([] if cpu in constraints else [cpu])

PLATFORMS = {
    name: {"libc": {}} | row | {"constraints": _constraints(row)}
    for name, row in TABLE["platforms"].items()
}

OS_CONSTRAINTS = TABLE["os"]

CPU_CONSTRAINTS = TABLE["cpu"]

EMULATED_BY = {name: row["emulated_by"] for name, row in PLATFORMS.items() if "emulated_by" in row}

def emulated_cells(cells):
    """Returns {platform: cell} for each platform without its own cell that runs a listed cell emulated."""
    return {platform: cell for platform, cell in EMULATED_BY.items() if cell in cells and platform not in cells}

GLIBC_FLOOR = TABLE["glibc"]

HOST_GLIBC_FLOOR = TABLE["host_glibc"]

MIN_OS_FLOOR = TABLE["min_os"]

HOST_PLATFORMS = [name for name, row in PLATFORMS.items() if row["host"]]

SUPPORTED_PLATFORMS = [name for name, row in PLATFORMS.items() if row["supported"]]
