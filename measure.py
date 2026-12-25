"""measure.py OS WORK VARIANT MODE: swaps WORK/out/VARIANT into the official tree and runs MODE:
smoke | preserve | packages | sysimage. VARIANT stock leaves the official libraries, stock4 is Julia 1.13.4.
VARIANT x+y takes codegen from x and internal from y; either may be stock."""
import collections, hashlib, os, pathlib, shutil, subprocess, sys, time
OS, WORK, VARIANT, MODES = sys.argv[1], pathlib.Path(sys.argv[2]).resolve(), sys.argv[3], sys.argv[4].split(",")
HERE = pathlib.Path(__file__).resolve().parent
TREE = WORK/("julia-1.13.4" if VARIANT == "stock4" else "julia")
FILE = {"windows": "bin/{}.dll", "macos": "lib/julia/{}.1.13.5.dylib", "linux": "lib/julia/{}.so.1.13.5"}[OS]
EXE = TREE/"bin"/("julia.exe" if OS == "windows" else "julia")
CPU = "generic" if OS == "macos" else "generic;sandybridge,-xsaveopt,clone_all;haswell,-rdrnd,base(1)"
SYSIMAGE = TREE/"lib/julia"/{"windows": "sys.dll", "macos": "sys.dylib", "linux": "sys.so"}[OS]
KEEP = WORK/"official"
if VARIANT != "stock4":
    codegen, _, internal = VARIANT.partition("+")
    for lib, source in (("libjulia-codegen", codegen), ("libjulia-internal", internal or codegen)):
        dst = TREE/FILE.format(lib); saved = KEEP/dst.name
        if not saved.exists(): KEEP.mkdir(exist_ok=True); shutil.copy2(dst, saved)
        src = saved if source == "stock" else WORK/"out"/source/dst.name
        dst.unlink(); shutil.copy2(src, dst)
        print("using", lib, source, hashlib.sha256(dst.read_bytes()).hexdigest()[:16])
base = {k: v for k, v in os.environ.items() if not k.startswith("JULIA")}
base |= {"JULIA_NUM_THREADS": "1", "JULIA_IMAGE_THREADS": "1", "JULIA_NUM_PRECOMPILE_TASKS": "1", "JULIA_PKG_OFFLINE": "true", "SOURCE_DATE_EPOCH": "0"}
def julia(*args, **env):
    r = subprocess.run([str(EXE), "--startup-file=no", *map(str, args)], env=base | env, capture_output=True, text=True, errors="replace", timeout=3000)
    if r.returncode: print("JULIA FAILED", r.returncode, args, "\nstdout:", r.stdout[-3000:], "\nstderr:", r.stderr[-6000:])
    return r
bad = 0
def compare(label, a, b):
    for name in sorted(a.keys() | b.keys()):
        x, y = a.get(name, b""), b.get(name, b"")
        diff = sum(p != q for p, q in zip(x, y)) + abs(len(x) - len(y)) if x != y else 0
        print(f"RESULT {OS} {VARIANT} {label} {name}: {'identical' if x == y else f'DIFFER {diff} bytes, sizes {len(x)} {len(y)}'} {hashlib.sha256(x).hexdigest()[:12]}", flush=True)
def image(root, script, *args, **env):
    r = julia(script, root, *args, JULIA_CPU_TARGET=CPU, **env)
    lines = r.stdout.split("\n")
    if r.returncode or len(lines) < 2: print(f"RESULT {OS} {VARIANT} {args}: BUILD FAILED"); return None, {}
    return lines[0].strip(), {pathlib.Path(p.strip()).suffix: pathlib.Path(p.strip()).read_bytes() for p in lines[1:] if p.strip()}
for mode in MODES:
    if mode == "smoke":
        for name, args in (("start", ["-e", "print(1+1)"]), ("exceptions", ["-O2", HERE/"exceptions.jl"]), ("libs", ["-e", 'using Libdl; foreach(println, filter(p -> occursin(r"julia-(codegen|internal)|stdc|LLVM", p), Libdl.dllist()))']),
                           ("compute", ["-O2", "-e", 'using LinearAlgebra, Printf, Dates; A=[1.0/(i+j) for i in 1:50,j in 1:50]; @printf("%.6f %s\\n", tr(A*A), string(big(2)^200)); println(sum(sort(rand(10^5))) > 0, " ", length(sprint(show, methods(+))) > 0)'])):
            r = julia(*args); print(f"RESULT {OS} {VARIANT} smoke {name}: exit {r.returncode}\n{r.stdout.strip()}", flush=True)
            if r.returncode: sys.exit(1)
    if mode == "preserve":
        for level in "0123":
            seen = collections.Counter(",".join(julia(f"-O{level}", HERE/"nested_preserve.jl").stdout.split("\n")).strip(",") for _ in range(20))
            print(f"RESULT {OS} {VARIANT} preserve -O{level}: {dict(seen)}", flush=True)
    if mode == "packages":
        root = WORK/"pkg"; shutil.rmtree(root, ignore_errors=True); root.mkdir()
        shutil.copy(HERE/"Ordinary.jl", root)
        _, first = image(root, HERE/"ordinary_image.jl")
        for i in range(2): compare(f"Ordinary build 1 and {i + 2}", first, image(root, HERE/"ordinary_image.jl")[1])
        for package, one, two in (("Churn", ("4M", "0"), ("1M", "0")), ("Leftover", ("4M", "0200"), ("4M", "4095")), ("Placed", ("4M", "1"), ("4M", "-64")), ("Listed", ("4M", "1"), ("4M", "2")), ("Cloned", ("4M", "-90000"), ("4M", "1"))):
            n, a = image(root, HERE/"package_image.jl", package, one[0], DX_TICKS=one[1])
            _, again = image(root, HERE/"package_image.jl", package, one[0], DX_TICKS=one[1])
            m, b = image(root, HERE/"package_image.jl", package, two[0], DX_TICKS=two[1])
            compare(f"{package} same input twice", a, again); compare(f"{package} other layout ({n}, {m})", a, b)
    if mode == "sysimage":
        root = WORK/"sys"; built = []
        for i in range(2):
            shutil.rmtree(root, ignore_errors=True); root.mkdir(); t = time.time()
            julia(f"--sysimage={SYSIMAGE}", "-Cgeneric", f"--output-o={root/'sys.o'}", HERE/"sysimage.jl")
            built.append({p.name: p.read_bytes() for p in root.iterdir()}); print(f"sysimage {i} took {time.time() - t:.0f}s", flush=True)
            keep = WORK/"sysout"; keep.mkdir(exist_ok=True)
            for p in root.iterdir(): (keep/f"{VARIANT}-{i}.sha").write_text(hashlib.sha256(p.read_bytes()).hexdigest())
        compare("sysimage twice", *built)
        if not built[0]: print(f"RESULT {OS} {VARIANT} sysimage: BUILD FAILED")
    if mode in ("fixed-random", "fixed-same"):
        assert OS == "linux" or mode == "fixed-random"
        flags = ["--gcthreads=1,0", "--heap-size-hint=1T", "--heap-target-increment=256M"]
        prefix = ["setarch", "-R"] if mode == "fixed-same" else []
        root = WORK/"sys"; hashes = []; names = []
        for i in range(4):
            shutil.rmtree(root, ignore_errors=True); root.mkdir()
            r = subprocess.run([*prefix, str(EXE), "--startup-file=no", *flags, f"--sysimage={SYSIMAGE}", "-Cgeneric", f"--output-o={root/'sys.o'}", str(HERE/"sysimage.jl")], env=base, capture_output=True, text=True, errors="replace", timeout=3000)
            if r.returncode: print(f"RESULT {OS} {VARIANT} {mode}: BUILD FAILED {r.returncode}", r.stderr[-3000:]); break
            data = (root/"sys.o").read_bytes(); hashes.append((hashlib.sha256(data).hexdigest()[:12], len(data)))
            names.append(subprocess.run(["nm", "-S", "--defined-only", str(root/"sys.o")], capture_output=True, text=True, errors="replace").stdout.splitlines())
            print(f"RESULT {OS} {VARIANT} {mode} build {i}: {hashes[-1]}", flush=True)
            changed = [(a, b) for a, b in zip(names[0], names[i]) if a.split()[1:] != b.split()[1:]]
            if hashes[i] != hashes[0]: print(f"  symbols {len(names[0])} {len(names[i])}, size or name changed: {len(changed)}", *changed[:8], sep="\n    ")
