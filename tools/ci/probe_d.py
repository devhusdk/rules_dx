import collections, concurrent.futures, glob, json, os, subprocess, sys
sys.stdout.reconfigure(errors="replace")
aq = json.load(open(sys.argv[1]))
root = sys.argv[2]
argv = aq["actions"][0]["arguments"]
os.makedirs("D:/dprobe", exist_ok=True); os.makedirs("D:/dumps", exist_ok=True)
key = r"HKLM\SOFTWARE\Microsoft\Windows\Windows Error Reporting\LocalDumps"
for name, kind, value in (("DumpFolder", "REG_EXPAND_SZ", r"D:\dumps"), ("DumpType", "REG_DWORD", "2"), ("DumpCount", "REG_DWORD", "6")):
    print(subprocess.run(["reg", "add", key, "/v", name, "/t", kind, "/d", value, "/f"], capture_output=True, text=True).stdout.strip())
env = {k: v for k, v in os.environ.items() if k in ("SystemRoot", "SYSTEMROOT", "TEMP", "TMP", "PATH", "USERPROFILE", "LOCALAPPDATA")}
base = os.path.dirname(os.path.dirname(root))
tools = [os.path.join(root, argv[0])]
for pat in (root + "/bazel-out/*/bin/external/*ldc*/**/ld[cm]*2.exe", base + "/external/*ldc*/**/ld[cm]*2.exe"):
    tools += sorted(glob.glob(pat, recursive=True))
print("\n".join(tools)); print(argv[-8:])
def one(exe, i):
    out = "D:/dprobe/%d.obj" % i
    if os.path.exists(out): os.remove(out)
    drop = ("-of=",)
    a = [exe] + [x for x in argv[1:] if not x.startswith(drop)] + ["-of=" + out]
    r = subprocess.run(a, cwd=root, env=env, capture_output=True, text=True, errors="replace")
    return r.returncode, os.path.getsize(out) if os.path.exists(out) else None, (r.stderr or r.stdout)[:300] if r.returncode else ""
for exe in tools:
    if exe.endswith("ldc2.exe"): continue
    with concurrent.futures.ThreadPoolExecutor(8) as pool:
        results = list(pool.map(lambda i: one(exe, i), range(120)))
    print(exe, collections.Counter(r[:2] for r in results))
    for r in [r for r in results if r[0]][:2]: print(r)
    sys.stdout.flush()
dumps = glob.glob("D:/dumps/*.dmp"); print(dumps)
cdb = glob.glob("C:/Program Files (x86)/Windows Kits/10/Debuggers/x64/cdb.exe")
for d in dumps[:3]:
    if cdb:
        r = subprocess.run([cdb[0], "-z", d, "-c", "!analyze -v; ~*k 40; lm; q"], capture_output=True, text=True, errors="replace", timeout=300)
        print(r.stdout[-9000:])
