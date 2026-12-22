"""Creates @dx_isolation_host, whose facts.json records the host state the isolation probes inspect."""

visibility("private")

_UNIX_DIRS = [
    ("/usr/local/bin", None),
    ("/usr/bin", None),
    ("/bin", None),
    ("/usr/sbin", None),
    ("/sbin", None),
    ("/usr/local", None),
    ("/opt", None),
    ("/usr/include", None),
    ("/usr/lib/gcc", None),
    ("/usr/libexec/gcc", None),
    ("/usr/lib", ["llvm-", "clang", "cuda", "nvidia-cuda-toolkit"]),
]

_WINDOWS_ROOTS = ["Python", "nodejs", "LLVM", "Microsoft Visual Studio", "Java", "Eclipse Adoptium"]

def _listing(rctx, directory, prefixes):
    path = rctx.path(directory)
    rctx.watch(path)
    if not path.exists:
        return None
    names = [entry.basename for entry in path.readdir(watch = "yes")]
    if prefixes != None:
        names = [name for name in names if any([name.startswith(prefix) for prefix in prefixes])]
    return sorted(names)

def _windows_dirs(rctx):
    drive = rctx.getenv("SystemDrive", "C:")
    program_files = rctx.getenv("ProgramFiles", drive + "\\Program Files")
    local = rctx.getenv("LOCALAPPDATA")
    if not local and rctx.getenv("USERPROFILE"):
        local = rctx.getenv("USERPROFILE") + "\\AppData\\Local"
    dirs = [
        (program_files, _WINDOWS_ROOTS),
        (rctx.getenv("ProgramFiles(x86)", drive + "\\Program Files (x86)"), _WINDOWS_ROOTS),
        (program_files + "\\Java", ["jdk"]),
        (program_files + "\\Eclipse Adoptium", ["jdk"]),
    ]
    if local:
        dirs.append((local + "\\Programs\\Python", ["Python"]))
    return dirs

def _kernel(rctx, windows):
    argv = ["cmd", "/c", "ver"] if windows else ["uname", "-r"]
    result = rctx.execute(argv)
    return result.stdout.strip() if result.return_code == 0 else ""

def _dx_isolation_host_impl(rctx):
    windows = rctx.os.name.startswith("windows")
    dirs = _windows_dirs(rctx) if windows else _UNIX_DIRS
    facts = {
        "arch": rctx.os.arch,
        "kernel": _kernel(rctx, windows),
        "listings": {directory: _listing(rctx, directory, prefixes) for directory, prefixes in dirs},
        "os": rctx.os.name,
    }
    rctx.file("REPO.bazel", "")
    rctx.file("BUILD.bazel", 'exports_files(["facts.json"], visibility = ["//visibility:public"])\n')
    rctx.file("facts.json", json.encode_indent(facts) + "\n")
    return rctx.repo_metadata(reproducible = False)

dx_isolation_host = repository_rule(
    implementation = _dx_isolation_host_impl,
    environ = ["SystemDrive", "ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA", "USERPROFILE"],
    local = True,
    doc = "Writes facts.json with the OS, kernel and the host tool and SDK directory listings the isolation probes look at.",
)
