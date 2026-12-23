"""Writes what a tool takes from the clock, the zone and the hash seed of its action."""

import os
import py_compile
import sys
import time
import zipfile
from pathlib import Path

report, bytecode = sys.argv[1:]
stamp = int(os.environ.get("SOURCE_DATE_EPOCH", time.time()))
entry = zipfile.ZipInfo("entry", time.localtime(stamp)[:6])
with Path(report).open("w", encoding="utf-8", newline="\n") as out:
    out.write(f"zone {time.tzname[0]} {time.timezone}\n")
    out.write(f"zip entry {entry.date_time}\n")
    out.write(f"hash {hash('dx')}\n")
py_compile.compile(__file__, cfile=bytecode, dfile="clock_probe.py", doraise=True)
