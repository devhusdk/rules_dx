"""Measure clang-cl compiles on Windows: main, path mapped in the hardlink sandbox, and path mapped without staging."""
import collections, concurrent.futures as cf, gzip, json, os, pathlib, re, shutil, statistics, subprocess, sys, time

ROOT = pathlib.Path.cwd()
OUT = pathlib.Path(os.environ["RUNNER_TEMP"]) / "evidence"
OUT.mkdir(parents=True, exist_ok=True)
TARGETS = ["@llvm-project//compiler-rt:builtins", "@protobuf//src/google/protobuf:protobuf_lite", "@googletest//:gtest"]
CHAIN = ROOT / "cc/private/toolchain/clang_cl/toolchains.bzl"
OFF = ["--remote_cache=", "--remote_executor=", "--disk_cache=", "--noremote_accept_cached", "--noremote_upload_local_results", "--bes_backend="]
VFS = [f"--experimental_profile_additional_tasks={t}" for t in ("vfs_stat", "vfs_dir", "vfs_link", "vfs_delete", "vfs_open", "vfs_md5")]
rows = []

def bazel(*args, check=True):
    p = subprocess.run(["bazel", *args], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
    if check and p.returncode:
        print(p.stdout[-6000:]); sys.exit(f"bazel {args[0]} failed: {p.returncode}")
    return p.stdout

def base():
    return pathlib.Path(subprocess.run(["bazel", "info", "output_base"], stdout=subprocess.PIPE, text=True, check=True).stdout.strip())

def drain(sandbox):
    trash = sandbox / "_moved_trash_dir"
    start = time.perf_counter()
    while trash.exists() and any(trash.iterdir()):
        time.sleep(0.2)
    return time.perf_counter() - start

def profile_summary(path):
    ev = json.loads(gzip.open(path, "rt", encoding="utf-8").read())["traceEvents"]
    total, count = collections.Counter(), collections.Counter()
    actions, by = [], collections.defaultdict(list)
    for e in ev:
        if e.get("ph") != "X":
            continue
        name, cat, d = e["name"], e.get("cat", ""), e.get("dur", 0) / 1000
        if cat == "action processing":
            if "Compiling" in name: actions.append(d)
            name = "Compiling" if "Compiling" in name else "other action"
        elif cat.startswith("Filesystem") or cat.startswith("VFS") or "/" in name or "\\" in name:
            name = "*"
        k = f"{cat} | {name}"
        total[k] += d; count[k] += 1; by[k].append(d)
    table = [(k, count[k], round(v), round(statistics.median(by[k]), 2)) for k, v in total.most_common(45)]
    return actions, table

def leg(name, chain, n, extra=()):
    shutil.copyfile(ROOT / ".measure" / f"{chain}_toolchains.bzl", CHAIN)
    flags = [*OFF, f"--per_file_copt=.*@-DDX_MEASURE={n}", *[x for x in extra if not x.startswith("--profile")]]
    bazel("build", "--nobuild", "--noshow_progress", *flags, "--", *TARGETS)
    prof = OUT / f"{n:02d}-{name}.profile.gz"
    start = time.perf_counter()
    out = bazel("build", "--noshow_progress", f"--profile={prof.as_posix()}", "--noslim_profile", *flags, "--", *TARGETS)
    wall = time.perf_counter() - start
    left = drain(base() / "sandbox")
    actions, table = profile_summary(prof)
    summary = re.findall(r"INFO: \d+ processes?:.*", out)
    row = dict(leg=n, name=name, wall_s=round(wall, 1), delete_after_s=round(left, 1), compiles=len(actions), median_ms=round(statistics.median(actions)), mean_ms=round(statistics.mean(actions)), processes=summary)
    rows.append(row)
    print(json.dumps(row), flush=True)
    for t in table: print("   ", *t)
    return row

def replay(name, n, jobs):
    def one(job):
        cwd, args, env = job
        s = time.perf_counter()
        p = subprocess.run([str(cwd / args[0]), *args[1:]], cwd=cwd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        return time.perf_counter() - s, p.returncode, p.stdout
    start = time.perf_counter()
    with cf.ThreadPoolExecutor(os.cpu_count()) as pool:
        res = list(pool.map(one, jobs))
    wall = time.perf_counter() - start
    bad = [r for r in res if r[1]]
    if bad: print("replay failures", len(bad), bad[0][2][-1500:])
    t = [r[0] * 1000 for r in res]
    row = dict(leg=n, name=name, wall_s=round(wall, 1), compiles=len(t), failed=len(bad), median_ms=round(statistics.median(t)), mean_ms=round(statistics.mean(t)))
    rows.append(row); print(json.dumps(row), flush=True)

def spawns(path):
    dec, text, i = json.JSONDecoder(), path.read_text(encoding="utf-8"), 0
    while i < len(text):
        while i < len(text) and text[i].isspace(): i += 1
        if i >= len(text): return
        o, i = dec.raw_decode(text, i)
        yield o

def keep(n):
    log = pathlib.Path(os.environ["RUNNER_TEMP"]) / "exec.json"
    leg("pr-sandbox-kept", "pr", n, ["--sandbox_debug", f"--execution_log_json_file={log.as_posix()}"])
    sand = base() / "sandbox" / "hardlink-sandbox"
    kept = sand.parent.parent / "kept"
    os.rename(sand, kept)
    trees = [next((d / "execroot").iterdir()) for d in kept.iterdir() if (d / "execroot").exists()]
    print("trees", len(trees))
    jobs, inputs, size, tops, setup, run, files = [], [], [], collections.Counter(), [], [], []
    for s in spawns(log):
        if s.get("mnemonic") != "CppCompile" or s.get("runner") != "hardlink-sandbox": continue
        a = s["commandArgs"]
        out = next(p["path"] for p in s["actualOutputs"] if p["path"].endswith(".obj"))
        mapped = re.sub(r"^bazel-out/[^/]+/", "bazel-out/cfg/", out)
        src = next(x for x in reversed(a) if re.search(r"\.(c|cc|cpp|S|s)$", x))
        cand = [t for t in trees if (t / src).exists() and (t / mapped).parent.exists()]
        inputs.append(len(s["inputs"])); size.append(sum(int(i.get("digest", {}).get("sizeBytes", 0)) for i in s["inputs"]))
        if not tops:
            for i in s["inputs"]: tops["/".join(i["path"].split("/")[:4])] += 1
            files = a
        m = s.get("metrics", {})
        setup.append(float(m.get("setupTime", "0s")[:-1])); run.append(float(m.get("executionWallTime", "0s")[:-1]))
        if not cand:
            print("no tree for", src); continue
        exact = cand[0]
        trees.remove(exact)
        env = {e["name"]: e["value"] for e in s.get("environmentVariables", [])}
        tmp = str(exact.parent.parent / "tmp")
        env |= {"TMP": tmp, "TEMP": tmp, "SYSTEMROOT": os.environ["SYSTEMROOT"], "SYSTEMDRIVE": os.environ["SYSTEMDRIVE"]}
        jobs.append((exact, a, env))
    print("logged inputs per compile: median", statistics.median(inputs), "max", max(inputs), "median MB", round(statistics.median(size) / 1e6, 1))
    print("inputs by root of the first compile:"); [print("   ", c, p) for p, c in tops.most_common(25)]
    print("setup s median", statistics.median(setup), "run s median", statistics.median(run))
    print("first command:", " ".join(files)[:2500])
    n_files = [sum(len(f) for _, _, f in os.walk(j[0])) for j in jobs[:4] + jobs[-4:]]
    n_dirs = [sum(1 for _ in os.walk(j[0])) for j in jobs[:4] + jobs[-4:]]
    print("files in a tree", n_files, "directories", n_dirs)
    links = collections.Counter()
    for j in jobs[-3:]:
        for dp, _, fs in os.walk(j[0]):
            for f in fs:
                links[os.stat(os.path.join(dp, f)).st_nlink > 1] += 1
    print("files that are hard links in the last 3 trees", dict(links))
    log.unlink()
    return jobs

for i, c in enumerate(("main", "pr")):
    leg(f"warmup-{c}", c, 90 + i)
jobs = keep(80)
replay("warmup-replay", 81, jobs)
order = ["main", "pr", "replay", "off", "off", "replay", "pr", "main"]
for n, kind in enumerate(order, 1):
    if kind == "main": leg("a-main", "main", n)
    elif kind == "pr": leg("b-pr-sandbox", "pr", n)
    elif kind == "off": leg("d-pr-output_paths-off", "pr", n, ["--experimental_output_paths=off"])
    else: replay("c-pr-mapped-no-staging", n, jobs)
leg("diag-pr-vfs", "pr", 70, VFS)
print("==== result")
for r in rows: print(json.dumps(r))
(OUT / "rows.json").write_text(json.dumps(rows, indent=1))
