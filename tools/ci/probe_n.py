import glob, gzip, json, os, sys
root = sys.argv[1]
paths = []
for base, dirs, files in os.walk(root):
    if any(p in base for p in ("external", "execroot", "disk-cache", "repo-contents")):
        dirs[:] = []
        continue
    paths += [os.path.join(base, f) for f in files if f.endswith("profile.gz")]
for p in sorted(paths, key=os.path.getmtime):
    try:
        text = gzip.open(p, "rt", errors="replace")
        try:
            data = text.read()
        except EOFError:
            data = gzip.decompress(open(p, "rb").read() + b"")
    except Exception as e:
        print(p, "unreadable", e)
        continue
    rows = []
    for line in data.splitlines():
        line = line.strip().rstrip(",")
        try:
            e = json.loads(line)
        except ValueError:
            continue
        if isinstance(e, dict) and e.get("dur", 0) > 3_000_000 and e.get("cat") not in ("critical path component",):
            rows.append((e["dur"] / 1e6, e["ts"] / 1e6, e.get("cat"), e.get("name", "")[:220], json.dumps(e.get("args", {}))[:160]))
    if not rows:
        continue
    print("==", p, os.path.getsize(p))
    for r in sorted(rows, reverse=True)[:45]:
        print("%8.1f @%7.1f %s | %s %s" % r)
