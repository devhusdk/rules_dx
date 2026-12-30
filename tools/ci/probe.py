import hashlib, json, os, shutil, subprocess, sys
aq = json.load(open(sys.argv[1]))
root = subprocess.run(["bazel", "info", "execution_root"], capture_output=True, text=True).stdout.strip()
act = aq["actions"][0]
argv = act["arguments"]
env = {e["key"]: e.get("value", "") for e in act["environmentVariables"]}
print("root", root); print("argv", argv); print("env", env)
src = "rust/tests/fixtures/clippy_long_type/lib.rs"
cfg = argv[argv.index("--remap-canonical-path") + 1]
cfgdir = os.path.dirname(cfg)
print("real config dir", os.listdir(os.path.join(root, cfgdir)), os.path.realpath(os.path.join(root, cfg)))
def absolute(a):
    a = a.replace("--sysroot=bazel-out", "--sysroot=" + root + "/bazel-out")
    if a.startswith("bazel-out/") and ("process_wrapper" in a or "clippy-driver" in a or "/lib/rustlib" in a):
        a = root + "/" + a
    return a
def run(where, name, change, copy=True):
    if copy:
        for f in [src, cfg]:
            os.makedirs(os.path.dirname(os.path.join(where, f)), exist_ok=True)
            if not os.path.exists(os.path.join(where, f)):
                shutil.copyfile(os.path.join(root, f), os.path.join(where, f))
    args, e = change([absolute(a) for a in argv], dict(env))
    outs = []
    fixed = []
    for i, a in enumerate(args):
        if a.startswith("--out-dir="):
            a = "--out-dir=probe_out"
        if a.startswith("--emit=metadata="):
            a = "--emit=metadata=probe_out/" + os.path.basename(a)
        if i and args[i-1] in ("--output-file", "--touch-file"):
            a = "probe_out/" + os.path.basename(a)
        fixed.append(a)
    out = os.path.join(where, "probe_out")
    shutil.rmtree(out, ignore_errors=True); os.makedirs(out)
    full = {k: v for k, v in os.environ.items() if k in ("SystemRoot", "SYSTEMROOT", "TEMP", "TMP", "PATH")}
    full.update(e)
    r = subprocess.run(fixed, cwd=where, env=full, capture_output=True, text=True, errors="replace")
    sums = [(f, hashlib.sha256(open(os.path.join(out, f), "rb").read()).hexdigest()[:12]) for f in sorted(os.listdir(out)) if f.endswith(".rmeta")]
    print(name, os.path.basename(where), r.returncode, sums, r.stderr[-300:] if r.returncode else "")
def same(a, e): return a, e
def noremap(a, e):
    i = a.index("--remap-canonical-path"); return a[:i] + a[i+2:], e
def nodirs(a, e):
    return [x for x in a if not x.startswith("--remap-path-prefix")], e
def onlypwd(a, e):
    return [x for x in a if not (x.startswith("--remap-path-prefix") and "${pwd}" not in x)], e
def noconf(a, e):
    os.makedirs("D:/noconf", exist_ok=True)
    e["CLIPPY_CONF_DIR"] = "D:/noconf"
    return a, e
def slash(a, e):
    e["CLIPPY_CONF_DIR"] = "${pwd}\\" + cfgdir.replace("/", "\\"); return a, e
def noconf_nowarn(a, e):
    a, e = noconf(a, e); return a + ["-Awarnings"], e
def nowarn(a, e): return a + ["-Awarnings"], e
def rustc(a, e): return [x.replace("clippy-driver", "rustc") for x in a if not x.startswith("-Aclippy") and "clippy::" not in x], e
def log(a, e): return a + ["-Zverbose-internals"], dict(e, RUSTC_BOOTSTRAP="1")
for name, change in [(f.__name__, f) for f in (same, noremap, nodirs, onlypwd, noconf, slash, nowarn, noconf_nowarn, rustc)]:
    for where in ("D:/p1/a", "D:/p2/longer/b"):
        run(where, name, change)
    run(root, name, change, copy=False)
real = os.path.join(root, "bazel-out")
