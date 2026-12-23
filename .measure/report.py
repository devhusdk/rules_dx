import collections, json, pathlib, statistics, sys

root = pathlib.Path(sys.argv[1])


def rows(name):
    path = root / name
    if not path.exists():
        return
    for line in path.read_text(encoding="utf-8-sig", errors="replace").splitlines():
        try:
            yield json.loads(line)
        except ValueError:
            pass


runs = []
for row in rows("tools.jsonl"):
    at, last = row["samples"][-1]
    cpu = [(ms, (s[0] + s[1]) / 1e7) for ms, s in row["samples"]]
    idle = longest = 0
    for (a, x), (b, y) in zip(cpu, cpu[1:]):
        idle = idle + b - a if y - x < 0.05 else 0
        longest = max(longest, idle)
    runs.append(dict(tool=row["tool"], first=row["first"], last=row["last"], start=row["start_ms"], wall=row["wall_ms"] / 1e3,
                     cpu=cpu[-1][1], idle=longest / 1e3, faults=last[2], procs=last[3], read=last[4] / 1e6, peak=last[7] / 1e6))
groups = collections.defaultdict(list)
for run in runs:
    groups[run["tool"]].append(run)
print("MEASURED tools: n, wall min/median/max s, cpu min/median/max s, median read MB, max peak MB")
for tool, all_ in sorted(groups.items(), key=lambda kv: -sum(r["wall"] for r in kv[1])):
    f = lambda key: "/".join(f"{fn(r[key] for r in all_):.1f}" for fn in (min, statistics.median, max))
    print(f"MEASURED {tool} n={len(all_)} wall={f('wall')} cpu={f('cpu')} read={statistics.median(r['read'] for r in all_):.0f} peak={max(r['peak'] for r in all_):.0f}")
print("MEASURED slowest 60")
for r in sorted(runs, key=lambda r: -r["wall"])[:60]:
    beside = sum(1 for o in runs if o is not r and o["start"] < r["start"] + r["wall"] * 1e3 and o["start"] + o["wall"] * 1e3 > r["start"])
    print("MEASURED " + " ".join(f"{k}={v:.1f}" if isinstance(v, float) else f"{k}={v}" for k, v in r.items()) + f" beside={beside}")
print("MEASURED machine, every 30 s")
for i, m in enumerate(rows("system.jsonl")):
    if i % 3 == 0:
        disks = " ".join(f"{d['name']}:q{d['queue']},idle{d['idle']},r{(d['read'] or 0) // 1000000},w{(d['write'] or 0) // 1000000}" for d in m["disks"] if d["name"] != "_Total")
        top = " ".join(f"{p['name']}x{p['count']}:{p['private_mb']}" for p in m["processes"][:5])
        print(f"MEASURED {m['at_ms']} cpu={m['cpu_pct']} avail={m['available_mb']} commit={m['committed_mb']}/{m['commit_limit_mb']} in={m['pages_in']} out={m['pages_out']} defender={m['defender_cpu_s']} {disks} | {top}")
