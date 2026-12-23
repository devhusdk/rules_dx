"""Writes what a tool takes from the clock, the zone and the hash seed of its action."""

import calendar
import os
import py_compile
import sys
import time
import zipfile
from pathlib import Path

report, bytecode = sys.argv[1:]
stamp = int(os.environ.get("SOURCE_DATE_EPOCH", time.time()))
local = time.localtime(stamp)
entry = zipfile.ZipInfo("entry", local[:6])
with Path(report).open("w", encoding="utf-8", newline="\n") as out:
    out.write(f"zone {os.environ.get('TZ')}\n")
    out.write(f"offset {calendar.timegm(local) - stamp}\n")
    out.write(f"zip entry {entry.date_time}\n")
    out.write(f"hash {hash('dx')}\n")
py_compile.compile(__file__, cfile=bytecode, dfile="clock_probe.py", doraise=True)
