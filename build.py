"""build.py OS WORK VARIANT TARGETS: builds the patched libraries into WORK/out/VARIANT.
WORK/dl holds the archives, WORK/julia the official tree. TARGETS is codegen, internal or both.
VARIANT: all | no-<patch> | fix | fixset | fixrev."""
import concurrent.futures as cf, os, pathlib, re, shutil, subprocess, sys, tarfile
OS, WORK, VARIANT, TARGETS = sys.argv[1], pathlib.Path(sys.argv[2]).resolve(), sys.argv[3], sys.argv[4]
HERE = pathlib.Path(__file__).resolve().parent
DL, JULIA, SRC, OBJ, OUT, GEN = WORK/"dl", WORK/"julia", WORK/"src", WORK/"obj", WORK/"out"/VARIANT, WORK/"gen"
WIN, MAC, LINUX = OS == "windows", OS == "macos", OS == "linux"
VERSION, SHORT = "1.13.5", "1.13"
ARCH = "aarch64" if MAC else "x86_64"
CC, CXX = ("clang", "clang++") if MAC else ("gcc", "g++")
ORDER = ["deterministic_image_fields", "deterministic_objectid", "zeroed_image_allocations", "zeroed_image_padding",
         "uncached_clock_boxes", "dead_nbits_stores", "deterministic_codegen_order", "nonnull_for_analyzer"]

def run(cmd, **kw):
    if "input" in kw: kw["input"] = kw["input"].encode()
    r = subprocess.run([str(c) for c in cmd], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, **kw)
    out = r.stdout.decode(errors="replace").replace("\r\n", "\n")
    if r.returncode:
        print("FAILED", " ".join(map(str, cmd))[:3000]); print(out[-12000:]); sys.exit(1)
    return out

def extract(name, archive, strip):
    out = WORK/"dep"/name
    if not out.exists():
        out.mkdir(parents=True)
        with tarfile.open(archive) as t:
            for m in t.getmembers():
                parts = m.name.removeprefix("./").split("/")[strip:]
                if not parts or not parts[0]: continue
                if m.issym() and WIN: continue
                m.name = "/".join(parts)
                if m.islnk(): m.linkname = "/".join(m.linkname.removeprefix("./").split("/")[strip:])
                t.extract(m, out, filter="tar")
    return out

pristine = extract("julia_src", DL/"julia-src.tar.gz", 1)
llvm = extract("llvm", DL/"llvm.tar.gz", 0)
uv = extract("uv", DL/"uv.tar.gz", 0)
zstd = extract("zstd", DL/"zstd.tar.gz", 0)
utf8 = extract("utf8proc", DL/"utf8proc.tar.gz", 1)
unwind = None if WIN else extract("unwind", DL/"unwind.tar.gz", 0)

def edit(rel, pairs):
    p = SRC/rel; s = p.read_bytes().decode()
    for old, new in pairs:
        assert s.count(old) == 1, (rel, old, s.count(old))
        s = s.replace(old, new)
    p.write_bytes(s.encode())

shutil.rmtree(SRC, ignore_errors=True); shutil.copytree(pristine, SRC)
dropped = VARIANT.removeprefix("no-") if VARIANT.startswith("no-") else None
assert dropped is None or dropped in ORDER, dropped
for name in ORDER:
    if name == dropped or VARIANT == "none": continue
    data = (HERE/"patches"/f"{name}.patch").read_bytes().decode()
    if VARIANT == "fix" and name == "deterministic_codegen_order":
        parts = re.split(r"(?m)^(?=--- a/)", data)
        kept = [p for p in parts if not p.startswith("--- a/src/llvm-alloc-")]
        assert len(parts) - len(kept) == 2
        data = "".join(kept)
    print(name, run(["patch", "-p1", "--binary", "--fuzz=0", "-d", SRC], input=data).strip())
if VARIANT.startswith("fix"):
    edit("src/llvm-alloc-opt.cpp", [("            if (extra_use.count(bb))\n                continue;\n", "")])
if VARIANT == "fixrev":
    s = (SRC/"src/llvm-alloc-opt.cpp").read_text()
    for name in ("use: use_info.uses", "preserve: use_info.preserves", "bb: bbs"):
        var, seq = name.split(": ")
        old = f"for (auto {name})"; assert old in s
        s = s.replace(old, f"for (auto {var}: llvm::reverse({seq}))")
    (SRC/"src/llvm-alloc-opt.cpp").write_bytes(s.encode())

GEN.mkdir(exist_ok=True)
def text(rel): return (SRC/rel).read_text()
major, minor, patch = VERSION.split(".")
(GEN/"julia_version.h").write_text(f'#ifndef JL_VERSION_H\n#define JL_VERSION_H\n#define JULIA_VERSION_STRING "{VERSION}"\n#define JULIA_VERSION_MAJOR {major}\n'
    f"#define JULIA_VERSION_MINOR {minor}\n#define JULIA_VERSION_PATCH {patch}\n#define JULIA_VERSION_IS_RELEASE 1\n#endif\n")
(GEN/"jl_internal_funcs.inc").write_text("".join(f"#define {m[1]} i{m[1]}\n" for l in text("src/jl_exported_funcs.inc").splitlines() if (m := re.search(r".*XX\((.+)\)", l))))
data = text("src/jl_exported_data.inc").splitlines()
(GEN/"jl_data_globals_defs.inc").write_text("".join(f"#define jl_{m[1]} ({to}{m[1]})\n" for tag, to in (("XX", "sysimg_global."), ("YY", "const_globals.jl"))
    for l in data if (m := re.search(tag + r"\(([^,]+), .*\)", l))))
(GEN/"julia.expmap").write_text(text("src/julia.expmap.in").replace("@JULIA_SHLIB_SYMBOL_VERSION@", f"JL_LIBJULIA_{SHORT}").replace("@LLVM_SHLIB_SYMBOL_VERSION@", "JL_LLVM_20.1"))

GCC = not MAC
cpp = ["-DJULIA_NUM_THREADS=1", "-DNDEBUG", "-DJL_NDEBUG", "-fasynchronous-unwind-tables", "-O3", "-fno-strict-aliasing", "-falign-functions", "-fvisibility=hidden", "-w"]
if not MAC: cpp += ["-march=x86-64", "-mtune=generic", "-fno-tree-tail-merge"]
if LINUX: cpp += ["-fPIC", "-ffunction-sections", "-fdata-sections", "-DJULIA_HAS_IFUNC_SUPPORT=1", "-DJL_USE_INTEL_JITEVENTS", "-DJL_USE_PERF_JITEVENTS"]
if MAC: cpp += ["-fPIC", "-D_LARGEFILE_SOURCE", "-D_DARWIN_USE_64_BIT_INODE=1", "-DHAVE_SSP=1", "-DLLVMLIBUNWIND", "-mmacosx-version-min=11.0"]
if WIN: cpp += ["-D_WIN32_WINNT=0x0602", "-DHAVE_SSP=1"]
cflags = cpp + ["-std=gnu11", "-D_FILE_OFFSET_BITS=64"]
if GCC: cflags += ["-fno-gnu-unique"]
if MAC: cflags += ["-mcrc"]
cxxflags = cpp + ["-std=c++17", "-fno-exceptions", "-funwind-tables", "-fno-rtti", "-D__STDC_CONSTANT_MACROS", "-D__STDC_FORMAT_MACROS", "-D__STDC_LIMIT_MACROS"]
if GCC: cxxflags += ["-fno-gnu-unique"]
if not WIN: cxxflags += ["-D_FILE_OFFSET_BITS=64"]
sysimg = {"windows": r"..\\lib\\julia\\sys.dll", "macos": "../lib/julia/sys.dylib", "linux": "../lib/julia/sys.so"}[OS]
uname = {"windows": "NT", "macos": "Darwin", "linux": "Linux"}[OS]
def inc(*dirs): return [f"-I{d}" for d in dirs]
lisp_inc = inc(SRC/"src/support", SRC/"src/flisp", uv/"include", utf8)
rt = ["-fno-omit-frame-pointer", "-fno-common", "-D_GNU_SOURCE", f'-DJL_BUILD_ARCH="{ARCH}"', f'-DJL_BUILD_UNAME="{uname}"', f'-DJL_SYSTEM_IMAGE_PATH="{sysimg}"', "-DLLVM_SHLIB"]
rt += inc(GEN, SRC/"src", SRC/"src/flisp", SRC/"src/support", uv/"include", utf8, SRC/"deps/valgrind", llvm/"include", zstd/"include") + ([] if WIN else inc(unwind/"include"))
lisp = ["-DJL_LIBRARY_EXPORTS_INTERNAL", "-DUTF8PROC_EXPORTS"]
internal = ["-DJL_LIBRARY_EXPORTS_INTERNAL", "-DBUILDING_UV_SHARED"]

def compile_all(jobs):
    def one(job):
        src, flags, cc, out = job
        out.parent.mkdir(parents=True, exist_ok=True)
        run([cc, *flags, "-c", src, "-o", out]); return out
    with cf.ThreadPoolExecutor(os.cpu_count()) as pool: return list(pool.map(one, jobs))

support = "hashing timefuncs ptrhash operators utf8 ios htable bitvector int2str libsupportinit arraylist strtod rle".split() + (["asprintf", "strptime", "_setjmp.win64"] if WIN else [])
flisp = "flisp builtins string equalhash table iostream julia_extensions".split()
def ext(d, n): return SRC/d/(n + (".S" if n.startswith("_setjmp") else ".c"))
common_objs = [OBJ/"common"/f"{n}.o" for n in ["utf8proc"] + ["s_"+x for x in support] + ["f_"+x for x in flisp]]
if "internal" in TARGETS or TARGETS == "both":
    if not (GEN/"julia_flisp.boot.inc").exists():
        jobs = [(utf8/"utf8proc.c", cflags + ["-DUTF8PROC_EXPORTS"], CC, OBJ/"common/utf8proc.o")]
        jobs += [(ext("src/support", n), cflags + lisp + lisp_inc, CC, OBJ/"common"/f"s_{n}.o") for n in support]
        jobs += [(ext("src/flisp", n), cflags + lisp + lisp_inc + ["-DUSE_COMPUTED_GOTO"], CC, OBJ/"common"/f"f_{n}.o") for n in flisp]
        jobs += [(SRC/"src/flisp/flmain.c", cflags + lisp + lisp_inc + ["-DUSE_COMPUTED_GOTO"], CC, OBJ/"flmain.o")]
        compile_all(jobs)
        exe = WORK/"flisp"/("flisp.exe" if WIN else "flisp"); exe.parent.mkdir(exist_ok=True)
        libs = "-static -lssp -lpsapi -lws2_32 -liphlpapi -lwinmm -ldbghelp -luserenv -lsecur32 -lole32 -luuid -luser32 -ladvapi32 -lshell32".split() if WIN else ["-framework", "CoreFoundation"] if MAC else "-lpthread -ldl -lm".split()
        run([CC, "-o", exe, OBJ/"flmain.o", *common_objs, uv/"lib/libuv.a", *libs])
        shutil.copy(SRC/"src/flisp/flisp.boot", exe.parent)
        boot = GEN/"julia_flisp.boot"
        print(run([exe, SRC/"src/mk_julia_flisp_boot.scm", SRC/"src", "jlfrontend.scm", boot]))
        raw = boot.read_bytes(); print("flisp boot bytes", len(raw))
        (GEN/"julia_flisp.boot.inc").write_text(",\n".join(", ".join(f"0x{b:x}" for b in raw[i:i+16]) for i in range(0, len(raw), 16)) + "\n")

OUT.mkdir(parents=True, exist_ok=True)
bindir, lib, private = JULIA/"bin", JULIA/"lib", JULIA/"lib/julia"
def win_link(name, objs, middle):
    system = f"-lpsapi -lkernel32 -lws2_32 -liphlpapi -lwinmm -ldbghelp -luserenv -lsecur32 {(bindir/'libatomic-1.dll').as_posix()} -lole32".split()
    crt = "-lmingwex -lmsvcrt-os -lmingw32 -lmingwex -lmsvcrt-os".split()
    mingw = ["-lmingw32", "-lgcc_s", "-lgcc", "-lmoldname", *crt, "-lkernel32", "-lpthread", "-ladvapi32", "-lshell32", "-luser32"]
    args = ["-m", "i386pep", "-shared", "-Bdynamic", "-e", "DllMainCRTStartup", "--enable-auto-image-base", "--allow-multiple-definition", "--no-insert-timestamp",
            "--out-implib", (OUT/f"{name}.a").as_posix(), "--stack", "8388608", "-o", (OUT/name).as_posix(), (private/"dllcrt2.o").as_posix(), (private/"crtbegin.o").as_posix(),
            *[o.as_posix() for o in objs], f"-L{private.as_posix()}", f"-L{lib.as_posix()}", f"-L{bindir.as_posix()}", *middle, (bindir/"libstdc++-6.dll").as_posix(),
            "--export-all-symbols", f"--version-script={(GEN/'julia.expmap').as_posix()}", "--no-whole-archive", *system, *mingw, "-lssp", *crt, (private/"crtend.o").as_posix()]
    rsp = OBJ/f"{name}.rsp"; rsp.write_text("\n".join(args))
    print(run(["ld", f"@{rsp.as_posix()}"])[-3000:])
def unix_link(stem, objs, whole, libs):
    if MAC:
        name = f"{stem}.{VERSION}.dylib"
        cmd = [CXX, "-shared", "-mmacosx-version-min=11.0", "-o", OUT/name, *objs, *[f"-Wl,-force_load,{w}" for w in whole], *libs, "-framework", "CoreFoundation",
               *[f"-Wl,-U,{s}" for s in ("__dyld_atfork_parent", "__dyld_atfork_prepare", "__dyld_dlopen_atfork_parent", "__dyld_dlopen_atfork_prepare")],
               "-Wl,-dead_strip", f"-Wl,-install_name,@rpath/{stem}.dylib", f"-Wl,-compatibility_version,{SHORT}", f"-Wl,-current_version,{VERSION}", "-Wl,-rpath,@loader_path/", "-Wl,-rpath,@loader_path/.."]
    else:
        name = f"{stem}.so.{VERSION}"
        cmd = [CXX, "-shared", "-o", OUT/name, *objs, "-Wl,--whole-archive", *whole, "-Wl,--no-whole-archive", *libs, f"-Wl,--version-script={GEN/'julia.expmap'}", "-Wl,-Bsymbolic-functions",
               "-Wl,-z,noexecstack", "-Wl,-rpath,$ORIGIN", "-Wl,-rpath,$ORIGIN/..", f"-Wl,-soname,{stem}.so.{SHORT}", "-ldl", "-lrt", "-lpthread", "-lm", "-latomic"]
    run(cmd)
def shipped(*globs):
    found = []
    for g in globs:
        hit = sorted(p for d in (lib, private) for p in d.glob(g) if p.is_file())
        assert hit, g
        found.append(hit[0])
    return found

if TARGETS in ("internal", "both"):
    c = "jltypes gf typemap smallintset ast builtins module interpreter symbol dlload sys init task array genericmemory staticdata toplevel jl_uv datatype simplevector runtime_intrinsics precompile jloptions mtarraylist threading scheduler stackwalk null_sysimage method jlapi signal-handling safepoint timing subtype rtutils crc32c ircode opaque_closure codegen-stubs gc-common gc-stacks gc-stock gc-debug gc-pages gc-page-profiler".split() + (["win32_ucontext"] if WIN else [])
    cc = "APInt-C processor coverage runtime_ccall engine gc-alloc-profiler gc-heap-snapshot".split()
    objs = compile_all([(SRC/"src"/f"{n}.c", cflags + rt + internal, CC, OBJ/VARIANT/f"{n}.o") for n in c] + [(SRC/"src"/f"{n}.cpp", cxxflags + rt + internal, CXX, OBJ/VARIANT/f"{n}.o") for n in cc])
    static = [llvm/"lib"/f"libLLVM{n}.a" for n in ("TargetParser", "Support", "Demangle")]
    if WIN: win_link("libjulia-internal.dll", objs + common_objs, ["-ljulia", "--whole-archive", (uv/"lib/libuv.a").as_posix(), "--no-whole-archive", *[s.as_posix() for s in static], "-lpsapi", "-lshell32", "-lole32", "-luuid", "-ladvapi32", "-lws2_32", "-lntdll", "-luuid", "-lole32", (zstd/"lib/libzstd.dll.a").as_posix()])
    else: unix_link("libjulia-internal", objs + common_objs, [uv/"lib/libuv.a"], static + shipped(*(["libjulia.1.13*.dylib", "libunwind*.dylib", "libz.1*.dylib", "libzstd.1*.dylib"] if MAC else ["libjulia.so.1.13", "libunwind.so.8", "libz.so.1", "libzstd.so.1"])))
if TARGETS in ("codegen", "both"):
    n = "aotcompile cgmemmgr codegen debuginfo disasm jitlayers llvm-alloc-helpers llvm-alloc-opt llvm-cpufeatures llvm-demote-float16 llvm-expand-atomic-modify llvm-final-gc-lowering llvm-gc-invariant-verifier llvm-julia-licm llvm-late-gc-lowering llvm-late-gc-lowering-stock llvm-linker llvm-multiversioning llvm-pass-helpers llvm-propagate-addrspaces llvm-ptls llvm-remove-addrspaces llvm-remove-ni llvm-simdloop llvm_api pipeline".split()
    objs = compile_all([(SRC/"src"/f"{x}.cpp", cxxflags + rt + ["-DJL_LIBRARY_EXPORTS_CODEGEN", "-DUSING_UV_SHARED"], CXX, OBJ/VARIANT/f"{x}.o") for x in n])
    if WIN: win_link("libjulia-codegen.dll", objs, [(bindir/"libLLVM-20jl.dll").as_posix(), "-lzstd" if (private/"libzstd.dll.a").exists() else (zstd/"lib/libzstd.dll.a").as_posix(), "-ljulia", "-ljulia-internal"])
    else: unix_link("libjulia-codegen", objs, [], shipped(*(["libLLVM*.dylib", "libjulia.1.13*.dylib", "libjulia-internal.1.13*.dylib", "libunwind*.dylib", "libz.1*.dylib", "libzstd.1*.dylib"] if MAC else ["libjulia.so.1.13", "libjulia-internal.so.1.13", "libLLVM.so.20.1jl", "libunwind.so.8", "libz.so.1", "libzstd.so.1"])))
shutil.rmtree(OBJ/VARIANT, ignore_errors=True)
print("built", VARIANT, TARGETS, [(p.name, p.stat().st_size) for p in OUT.iterdir()])
