import ctypes, hashlib, json, os, shutil, subprocess, sys
sys.stdout.reconfigure(errors="replace")
root = sys.argv[2]
runs = [json.loads(l) for l in open(sys.argv[1], encoding="utf-8")]
print(len(runs), "replays")
def rm(p, copy=None):
    b = open(p, "rb").read()
    if copy: open(copy, "wb").write(b)
    return hashlib.sha256(b).hexdigest()[:12], len(b)
seen = 0
for n, r in enumerate(runs):
    if not any("clippy-driver" in a for a in r["args"]): continue
    seen += 1
    meta = [b for a, b in r["outputs"] if b.endswith(".rmeta")][0]
    built = os.path.join(root, [a for a, b in r["outputs"] if a.endswith(".rmeta")][0])
    print("== replay", n, "cwd", r["cwd"]); print("env", {k: v for k, v in r["env"].items() if "CARGO" not in k})
    print("built", rm(built) if os.path.exists(built) else "gone", "replayed", rm(os.path.join(r["cwd"], meta)))
    cfg = r["args"][r["args"].index("--remap-canonical-path") + 1]
    real = os.path.join(r["cwd"], cfg)
    print("cfg", cfg, "realpath", os.path.realpath(real), "links", os.stat(real).st_nlink)
    print(subprocess.run(["fsutil", "hardlink", "list", real], capture_output=True, text=True).stdout[:1500])
    print("remaps", [a for a in r["args"] if "remap" in a], "sysroot", [a for a in r["args"] if "sysroot" in a])
    def run(name, cwd=r["cwd"], env=None, args=None, extra=[]):
        e = dict(r["env"], **(env or {}))
        a = (args or r["args"]) + extra
        out = os.path.join(cwd, meta)
        if os.path.exists(out): os.chmod(out, 0o666); os.remove(out)
        p = subprocess.run([r["program"]] + a, cwd=cwd, env=e, capture_output=True, text=True, errors="replace")
        print("%-14s" % name, p.returncode, rm(out) if os.path.exists(out) else "none", p.stderr[-400:] if p.returncode else "")
        return p
    run("again")
    run("again2")
    dep = os.path.join(r["cwd"], "x.d")
    run("depinfo", extra=["--emit=dep-info=x.d"])
    if os.path.exists(dep): print(open(dep, errors="replace").read()[:1500])
    for k in ("TZ", "HOME", "LANG", "USER"):
        if k in r["env"]:
            e = dict(r["env"]); e.pop(k); old = r["env"]; r["env"] = e; run("no " + k); r["env"] = old
    run("temp", env={k: "D:\\dx-temp" for k in ("TMP", "TEMP", "TMPDIR")})
    run("path", env={"PATH": os.environ["PATH"]})
    run("absprog")
    i = r["args"].index("--remap-canonical-path")
    run("noremap", args=r["args"][:i] + r["args"][i+2:])
    for form in ("\\\\?\\", ""):
        run("map " + repr(form), extra=["--remap-path-prefix=" + form + os.path.realpath(real) + "=" + cfg])
    data = open(real, "rb").read(); os.chmod(real, 0o666); os.remove(real); open(real, "wb").write(data)
    run("copied cfg")
    src = [a for a in r["args"] if a.endswith("lib.rs")][0]
    print("src", os.stat(os.path.join(r["cwd"], src)).st_nlink)
    data = open(os.path.join(root, src), "rb").read(); s = os.path.join(r["cwd"], src)
    print("src same", data == open(s, "rb").read())
    run("in execroot sysroot", args=[a.replace("--sysroot=", "--sysroot=" + root + "/") for a in r["args"]])
    short = "D:/zz%d" % n
    shutil.copytree(r["cwd"], short, dirs_exist_ok=True)
    run("copied root", cwd=short)
    if seen == 3: break
