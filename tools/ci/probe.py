import json, os, re, subprocess, sys, hashlib, shutil

root, dump = sys.argv[1], sys.argv[2]
os.chdir(root)
data = json.load(open(dump, encoding="utf-8"))
acts = {}
for a in data["actions"]:
    out = a["arguments"][a["arguments"].index("-o") + 1]
    name = out.rsplit("/", 1)[1].replace(".pic.obj", ".obj")
    missing = [x for x in a["arguments"] if x.endswith(".obj") and x != out and not x.startswith("-") and not os.path.exists(x)]
    if name in ("greet.obj", "scale.rdc.obj", "scale_upstream_dlink.rdc.obj") and not missing:
        acts.setdefault(name, a)
print("found", sorted(acts))

def run(tag, a, extra=(), sub=None, env2=None, ccbin=None, show=False):
    args = list(a["arguments"])
    i = args.index("-o") + 1
    old = args[i]
    new = "%s/%s/%s" % (sub or "bazel-out/probe/bin/x", "o", os.path.basename(old))
    os.makedirs(os.path.dirname(new), exist_ok=True)
    args = [x.replace(old, new) for x in args]
    if ccbin:
        args[args.index("-ccbin") + 1] = ccbin
    env = {e["key"]: e["value"] for e in a["environmentVariables"]}
    env["PATH"] = env["PATH"].replace("/bin:/usr/bin", "C:/Windows/system32")
    for k in ("SYSTEMROOT", "SYSTEMDRIVE", "TMP", "TEMP", "PATHEXT", "COMSPEC"):
        if k in os.environ:
            env[k] = os.environ[k]
    env.update(env2 or {})
    exe = os.path.abspath(args[0])
    p = subprocess.run([exe] + args[1:] + list(extra), env=env, capture_output=True, text=True, errors="replace")
    if show or p.returncode:
        print("== %s rc=%s" % (tag, p.returncode))
        print((p.stdout + p.stderr)[:6000])
    if p.returncode or "--dryrun" in extra:
        return None
    b = open(new, "rb").read()
    os.remove(new)
    return b

def ctx(b, i):
    s = max(0, i - 40)
    return re.sub(rb"[^ -~]", b".", b[s:i + 60]).decode()

def diff(tag, x, y):
    if x is None or y is None:
        print("-- %s: no output" % tag)
        return
    if x == y:
        print("-- %s: SAME %d" % (tag, len(x)))
        return
    n = min(len(x), len(y))
    d = [i for i in range(n) if x[i] != y[i]]
    r = []
    for i in d:
        if not r or i > r[-1][1] + 16:
            r.append([i, i])
        r[-1][1] = i
    print("-- %s: DIFF sizes %d %d, %d ranges" % (tag, len(x), len(y), len(r)))
    for s, e in r[:14]:
        print("   %x-%x\n      %s\n      %s" % (s, e, ctx(x, s), ctx(y, s)))

cd = os.getcwd()
DET = "-Xcompiler=/experimental:deterministic"
O2 = "bazel-out/probe-other-longer/bin/x"
for name, a in acts.items():
    print("######## " + name)
    run("dryrun", a, ["--dryrun"], show=True)
    diff("base twice", run("b", a), run("b", a))
    diff("det twice", run("b", a, [DET]), run("b", a, [DET]))
    T = "--objdir-as-tempdir"
    diff("objdir twice", run("b", a, [T]), run("b", a, [T]))
    diff("det+objdir twice", run("b", a, [DET, T]), run("b", a, [DET, T]))
    diff("det+objdir other dir", run("b", a, [DET, T]), run("b", a, [DET, T], sub=O2))
    for label, m in [
        ("abs", lambda c: "-Xcompiler=/pathmap:%s\\bazel-out\\%s=bazel-out\\cfg" % (cd, c)),
        ("rel", lambda c: "-Xcompiler=/pathmap:bazel-out\\%s=bazel-out\\cfg" % c),
        ("cdvar", lambda c: "-Xcompiler=/pathmap:%%CD%%\\bazel-out\\%s=bazel-out\\cfg" % c),
    ]:
        diff("det+objdir+pathmap " + label, run(label, a, [DET, T, m("probe")]), run(label, a, [DET, T, m("probe-other-longer")], sub=O2))
    ev = lambda c: {"CL": "/experimental:deterministic /pathmap:%s\\bazel-out\\%s=bazel-out\\cfg" % (cd, c)}
    diff("CL env", run("CL", a, [T], env2=ev("probe")), run("CL", a, [T], env2=ev("probe-other-longer"), sub=O2))
    bat = os.path.join(cd, "probe-cl", "cl.bat")
    os.makedirs(os.path.dirname(bat), exist_ok=True)
    open(bat, "w").write('@echo off\r\necho WRAPPED %*\r\ncl.exe %*\r\n')
    run("ccbin bat", a, [T], ccbin="probe-cl/cl.bat", show=True)
