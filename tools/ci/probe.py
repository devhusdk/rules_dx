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
O2 = "bazel-out/probe-other-longer/bin/x"
prof = [os.path.join(os.path.dirname(a["arguments"][0]), "nvcc.profile") for a in acts.values()][0]
text = open(prof).read()
D = "/experimental:deterministic "
VARIANTS = {
    "abs-env": 'CL += ' + D + '/pathmap:' + cd + '\\$(DX_CFG)=bazel-out\\cfg /pathmap:' + cd + '=.\n',
    "back": 'CL += ' + D + '"/pathmap:$(_HERE_)\\..\\..\\..\\..\\$(DX_CFG)=bazel-out\\cfg" "/pathmap:$(_HERE_)\\..\\..\\..\\..=."\n',
    "back-cfg-only": 'CL += ' + D + '"/pathmap:$(_HERE_)\\..\\..\\..\\..\\$(DX_CFG)=bazel-out\\cfg"\n',
    "fwd": 'CL += ' + D + '"/pathmap:$(_HERE_)/../../../../$(DX_CFG)=bazel-out\\cfg" "/pathmap:$(_HERE_)/../../../..=."\n',
}
os.chmod(prof, 0o666)
for name, a in acts.items():
    print("######## " + name)
    for tag, line in VARIANTS.items():
        open(prof, "w", newline="\n").write(text + "\n" + line)
        ev = lambda c: {"DX_CFG": "bazel-out\\" + c}
        if name == "greet.obj":
            env = dict(os.environ, **ev("probe"))
            p = subprocess.run([os.path.abspath(a["arguments"][0]), "--dryrun", "-ccbin", "x", "-c", a["arguments"][a["arguments"].index("-c") + 1]], env=env, capture_output=True, text=True)
            print("\n".join(x for x in (p.stdout + p.stderr).splitlines() if "$ CL=" in x))
        x = run(tag, a, env2=ev("probe"))
        y = run(tag, a, env2=ev("probe-other-longer"), sub=O2)
        diff(tag, x, y)
        if x:
            low = x.lower()
            print("   execroot in object:", low.count(cd.lower().encode()), "bazel-out/probe:", low.count(b"probe"))
open(prof, "w", newline="\n").write(text)
