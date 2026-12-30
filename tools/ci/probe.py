import json, os, re, subprocess, sys, difflib, shutil

root, dump = sys.argv[1], sys.argv[2]
os.chdir(root)
data = json.load(open(dump, encoding="utf-8"))
act = None
for a in data["actions"]:
    out = a["arguments"][a["arguments"].index("-o") + 1]
    if out.endswith("axpy_upstream/axpy.rdc.obj") or out.endswith("axpy_upstream/axpy.rdc.pic.obj"):
        act = act or a
args0 = act["arguments"]
print(" ".join(args0)[:3500])
old = args0[args0.index("-o") + 1]
cfg = old.split("/")[1]

def run(sub, extra=(), env2=None, drop=()):
    new = old.replace(cfg, sub, 1)
    os.makedirs(os.path.dirname(new), exist_ok=True)
    args = []
    for x in args0:
        if x in drop:
            continue
        if x.startswith("-Xcompiler=/pathmap:"):
            x = x.replace(cfg, sub)
        args.append(x.replace(old, new))
    env = {e["key"]: e["value"] for e in act["environmentVariables"]}
    env["PATH"] = env.get("PATH", "").replace("/bin:/usr/bin", "C:/Windows/system32")
    for k in ("SYSTEMROOT", "SYSTEMDRIVE", "TMP", "TEMP", "PATHEXT", "COMSPEC"):
        if k in os.environ:
            env[k] = os.environ[k]
    env.update(env2 or {})
    p = subprocess.run([os.path.abspath(args[0])] + args[1:] + list(extra), env=env, capture_output=True, text=True, errors="replace")
    if p.returncode or "--dryrun" in extra:
        print("rc", p.returncode, (p.stdout + p.stderr)[:9000])
    if p.returncode or "--dryrun" in extra:
        return None
    return open(new, "rb").read()

def ctx(b, s, e):
    c = b[max(0, s - 48):e + 48]
    return re.sub(rb"[^ -~]", b".", c).decode() + "   " + b[s:e + 1].hex()

def diff(tag, x, y):
    if x is None or y is None:
        return print("--", tag, "no output")
    if x == y:
        return print("--", tag, "SAME", len(x))
    d = [i for i in range(min(len(x), len(y))) if x[i] != y[i]]
    r = []
    for i in d:
        if not r or i > r[-1][1] + 16:
            r.append([i, i])
        r[-1][1] = i
    print("--", tag, "DIFF", len(x), len(y), len(r), "ranges")
    for s, e in r[:8]:
        print("  ", s, e, "\n     ", ctx(x, s, e), "\n     ", ctx(y, s, e))

a = run(cfg)
diff("same twice", a, run(cfg))
diff("tz", a, run(cfg, env2={"TZ": "America/New_York"}))
b = run("other-config")
diff("other config", a, b)
run(cfg, ["--dryrun"])
files = {}
for sub in (cfg, "other-config"):
    keep = os.path.join(os.environ["RUNNER_TEMP"], "keep-" + sub)
    os.makedirs(keep, exist_ok=True)
    run(sub, ["--keep", "--keep-dir", keep], drop=("--objdir-as-tempdir",))
    files[sub] = {n: open(os.path.join(keep, n), "rb").read() for n in os.listdir(keep)}
one, two = files[cfg], files["other-config"]
for n in sorted(set(one) | set(two)):
    x, y = one.get(n), two.get(n)
    if x is None or y is None:
        print("only one side:", n)
        continue
    print(n, len(x), "SAME" if x == y else "DIFF", "anon:", sorted(set(re.findall(rb"_GLOBAL__N__\w{0,60}", x)))[:3])
    if x != y and not n.endswith((".obj", ".cubin", ".fatbin")):
        for l in list(difflib.unified_diff(x.decode(errors="replace").splitlines(), y.decode(errors="replace").splitlines(), lineterm="", n=0))[:14]:
            print("    ", l[:400])
