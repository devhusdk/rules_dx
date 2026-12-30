import collections, concurrent.futures, json, os, subprocess, sys
aq = json.load(open(sys.argv[1]))
root = subprocess.run(["bazel", "info", "execution_root"], capture_output=True, text=True).stdout.strip()
argv = aq["actions"][0]["arguments"]
os.makedirs("D:/dprobe", exist_ok=True)
env = {k: v for k, v in os.environ.items() if k in ("SystemRoot", "SYSTEMROOT", "TEMP", "TMP", "PATH")}
exe = os.path.join(root, argv[0])
print(exe, os.path.getsize(exe), argv[-6:])
def one(i, extra):
    a = [exe] + extra + [x for x in argv[1:] if not x.startswith("-of=")] + ["-of=D:/dprobe/%d.obj" % i]
    r = subprocess.run(a, cwd=root, env=env, capture_output=True, text=True, errors="replace")
    return r.returncode, (r.stderr or r.stdout)[:600] if r.returncode else ""
for label, workers, count, extra in (("serial", 1, 15, []), ("four", 4, 60, []), ("eight", 8, 60, [])):
    with concurrent.futures.ThreadPoolExecutor(workers) as pool:
        results = list(pool.map(lambda i: one(i, extra), range(count)))
    print(label, collections.Counter(r[0] for r in results))
    for r in [r for r in results if r[0]][:3]:
        print(r)
    sys.stdout.flush()
