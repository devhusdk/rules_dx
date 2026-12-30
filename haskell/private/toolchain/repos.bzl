"""Hermetic GHC acquisition."""

load("//core:deb_closure.bzl", "deb_closure")
load("//core:fetch.bzl", "fetch_pin", "fetch_pinned")
load("//core:host.bzl", "host_cell_of")
load(":package_db.bzl", "boot_packages", "exec_path", "package_conf", "package_dirs", "package_imports")

visibility(["//haskell/tests"])

CLOSURE_DIR = "dx_closure"

HOST_CLOSURE_DIR = "dx_host_closure"

TARGET_DIR = "_target"

ARCHIVE_DIR = "_archive"

BSDTAR = {
    "linux_arm64": Label("@bsd_tar_toolchains_linux_arm64//:tar"),
    "linux_x86_64": Label("@bsd_tar_toolchains_linux_amd64//:tar"),
    "macos_arm64": Label("@bsd_tar_toolchains_darwin_arm64//:tar"),
}

LIBDIR = "lib"

VERSION_FILE = "DX_GHC_VERSION"

_CELL_FIELDS = [
    "apks",
    "boot_packages",
    "cabal",
    "exe_suffix",
    "ghc",
    "ghc_libdir_triple",
    "gmp_license",
    "host",
    "loader",
    "loader_aliases",
    "locale",
    "mingw_cc",
    "runtime",
]

def cell_pin(cell):
    """Returns the JSON of the cell fields ghc_repo reads."""
    return json.encode({field: getattr(cell, field) for field in _CELL_FIELDS if hasattr(cell, field)})

def decode_cell(pin):
    """Returns the cell cell_pin encoded."""
    fields = json.decode(pin)
    for field in ["cabal", "ghc"]:
        fields[field] = struct(**fields[field])
    for field in ["apks", "runtime"]:
        fields[field] = [struct(**package) for package in fields.get(field, [])]
    return struct(**fields)

def runtime_urls(package):
    """Returns the mirror URLs of one pinned runtime .deb."""
    return package.urls

def ghc_library_dir_name(entries, cell, version):
    """Returns the one bindist lib entry that is the cell's library directory, with or without an ABI suffix."""
    prefix = cell.ghc_libdir_triple + "-ghc-" + version
    found = [entry for entry in entries if entry == prefix or entry.startswith(prefix + "-")]
    if len(found) != 1:
        fail("GHC bindist lib holds {} library directories for {}, not one: {}".format(len(found), prefix, found))
    return found[0]

def cross_libdir_moves(host_entries, target_entries, host, version):
    """Returns the host lib entries a cross cell drops and the target lib entries it takes."""
    keep = ghc_library_dir_name(host_entries, host, version)
    return [entry for entry in host_entries if entry != keep], [entry for entry in target_entries if entry != keep]

def cell_matches_host(cell, os_name, arch):
    """Returns whether the cell's binaries run on the host."""
    return cell.host == host_cell_of(os_name, arch)

_STUB_BUILD = """load("@rules_cc//cc:cc_library.bzl", "cc_library")
{cc_loads}load("@rules_haskell//haskell:defs.bzl", "haskell_import", "haskell_toolchain")

package(default_visibility = ["//visibility:public"])

exports_files(["{version_file}"])
{libraries}
haskell_toolchain(
    name = "toolchain-impl",
    cross_compile = {cross_compile},
    docdir_path = "doc",
    fully_static_link = {fully_static_link},
    libdir = [":libdir"],
    libraries = {library_labels},{llvm}{ghc_flags}
    locale = "{locale}",
    static_runtime = {static_runtime},
    tools = [":bin"],
    version = "{version}",
)

filegroup(
    name = "bin",
    srcs = {tools},
)

filegroup(
    name = "libdir",
    srcs = ["{libdir}/settings"],
)

filegroup(
    name = "cabal",
    srcs = ["cabal/cabal{exe_suffix}"],
)

filegroup(
    name = "ghc_exe",
    srcs = ["bin/ghc{exe_suffix}"],
)

filegroup(
    name = "ghc_files",
    srcs = [":bin", ":libdir"],
)

filegroup(
    name = "ghc_libraries",
    srcs = [],
)

cc_library(
    name = "gmp",
)

filegroup(
    name = "licenses",
    srcs = [],
)
{cc}"""

_STUB_LIBRARY = """
haskell_import(
    name = "{name}",
    id = "{name}",
)
"""

GHC_TOOLS = ["ghc", "ghc-pkg", "hsc2hs", "haddock", "runghc", "hpc"]

def stub_build(host, cell, llvm_backend, version):
    """Returns the BUILD file of a GHC repository whose bindist does not run on this host, declaring every target of a fetched one over files that are never fetched."""
    libraries = toolchain_libraries(cell)
    mingw_cc = getattr(cell, "mingw_cc", False)
    return _STUB_BUILD.format(
        cc = _MINGW_CC_BUILD.format(mingw = repr(["mingw/bin/clang.exe"])) if mingw_cc else "",
        cc_loads = _MINGW_CC_LOADS if mingw_cc else "",
        cross_compile = host != cell,
        exe_suffix = host.exe_suffix,
        fully_static_link = bool(getattr(cell, "apks", [])),
        libdir = LIBDIR,
        libraries = "".join([_STUB_LIBRARY.format(name = name) for name in libraries]),
        library_labels = repr([":" + name for name in libraries]),
        llvm = llvm_toolchain_attrs(llvm_backend),
        locale = host.locale,
        ghc_flags = ghc_flag_attrs(cell),
        static_runtime = cell.exe_suffix == ".exe",
        tools = repr(["bin/{}{}".format(tool, host.exe_suffix) for tool in GHC_TOOLS]),
        version = version,
        version_file = VERSION_FILE,
    )

GMP_PACKAGE = "ghc-bignum"

def toolchain_libraries(cell):
    """Returns the sorted libraries one cell's bindist ships."""
    return sorted(cell.boot_packages)

WINDOWS_DROPPED_IMPORT_LIBS = [
    "libstdc++.dll.a",
    "libpthread.dll.a",
    "libwinpthread.dll.a",
    "libz.dll.a",
    "libc++.dll.a",
]

def dropped_import_libs(paths):
    """Returns the paths whose file name is a dropped Windows import library."""
    return [path for path in paths if path.rsplit("/", 1)[-1] in WINDOWS_DROPPED_IMPORT_LIBS]

def unused_profiling_files(paths, static):
    """Returns the paths of the libraries and interfaces that only a profiled, dynamically linked program reads, and with `static` those of a statically linked one too."""
    suffixes = [".p_dyn_hi"] + ([".p_hi", "_p.a"] if static else [])
    return [path for path in paths if any([path.endswith(suffix) for suffix in suffixes]) or "_p-ghc" in path.rsplit("/", 1)[-1]]

def host_path(settings):
    """Returns whether settings text quotes an absolute host path."""
    if "\"/" in settings:
        return True
    for drive in "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz".elems():
        if "\"" + drive + ":" in settings:
            return True
    return False

GHC_DROPPED_PATHS = [
    "INSTALL",
    "Makefile",
    "README",
    "build.mk",
    "completion",
    "config.guess",
    "config.mk.in",
    "config.sub",
    "configure",
    "default.host.target.in",
    "default.target.in",
    "doc",
    "docs-utils",
    "install-sh",
    LIBDIR + "/html",
    LIBDIR + "/latex",
    "manpage",
    "mk",
    "share",
    "wrappers",
]

NO_HOST_TOOL = "dx-no-host-tool"

BUNDLED_TOOLS = ["Merge objects command", "windres command", "ar command"]

BUNDLED_FLAGS = ["C compiler flags", "C++ compiler flags", "C compiler link flags"]

MINGW_ROOT = "$topdir/../mingw/"

PE_LINK_FLAG = "-optl-Wl,--no-insert-timestamp"

ELF_CABAL_LINK_FLAG = "-optl-Wl,--strip-debug"

SETTINGS = {
    "C compiler command": NO_HOST_TOOL,
    "C compiler flags": "",
    "C++ compiler command": NO_HOST_TOOL,
    "C++ compiler flags": "",
    "C compiler link flags": "",
    "CPP command": NO_HOST_TOOL,
    "Haskell CPP command": NO_HOST_TOOL,
    "JavaScript CPP command": NO_HOST_TOOL,
    "C-- CPP command": NO_HOST_TOOL,
    "Merge objects command": NO_HOST_TOOL,
    "ar command": NO_HOST_TOOL,
    "ranlib command": NO_HOST_TOOL,
    "otool command": NO_HOST_TOOL,
    "install_name_tool command": NO_HOST_TOOL,
    "windres command": NO_HOST_TOOL,
    "LLVM llc command": NO_HOST_TOOL,
    "LLVM opt command": NO_HOST_TOOL,
    "LLVM llvm-as command": NO_HOST_TOOL,
}

_GHC_BUILD = """load("@rules_cc//cc:cc_import.bzl", "cc_import")
load("@rules_cc//cc:cc_library.bzl", "cc_library")
{cc_loads}load("@rules_haskell//haskell:defs.bzl", "haskell_import", "haskell_toolchain")
{musl_loads}
package(default_visibility = ["//visibility:public"])

exports_files(["{version_file}"])

{libraries}
{profiling_aliases}
haskell_toolchain(
    name = "toolchain-impl{suffix}",
    cross_compile = {cross_compile},
    docdir_path = "doc",
    fully_static_link = {fully_static_link},
    libdir = [":libdir"],{libdir_directories}
    libraries = {toolchain_libraries},{llvm}{ghc_flags}
    locale = "{locale}",
    static_runtime = {static_runtime},
    tools = [":{tools}"],
    version = "{version}",
)

filegroup(
    name = "bin",
    srcs = glob(["bin/*"]),
)
{musl}
filegroup(
    name = "libdir",
    srcs = glob({libdir_globs}){mingw},
)

filegroup(
    name = "cabal",
    srcs = ["cabal/cabal{exe_suffix}"],
)

filegroup(
    name = "ghc_exe{suffix}",
    {ghc_exe}
)

filegroup(
    name = "ghc_files{suffix}",
    srcs = [":{tools}", ":libdir"],
)

filegroup(
    name = "ghc_libraries{suffix}",
    srcs = glob({library_globs}, allow_empty = True),
)

{gmp}

filegroup(
    name = "licenses",
    srcs = glob(["{closure}/licenses/*"]),
)
{cc}"""

_DBG_SETTING = """
config_setting(
    name = "dbg",
    values = {"compilation_mode": "dbg"},
)
"""

_PROFILING_ALIAS = """
alias(
    name = "{name}",
    actual = select({{
        ":dbg": "@{repo}//:{name}",
        "//conditions:default": ":{name}{suffix}",
    }}),
)
"""

_WITHOUT_PROFILING = "-without-profiling"

def profiling_aliases(repo):
    """Returns the aliases that take the toolchain, the compiler and its files from one repository, which is `repo` in `dbg`."""
    return _DBG_SETTING + "".join([
        _PROFILING_ALIAS.format(name = name, repo = repo, suffix = _WITHOUT_PROFILING)
        for name in ["ghc_exe", "ghc_files", "ghc_libraries", "toolchain-impl"]
    ])

_MUSL_LOADS = """load("@rules_dx//haskell/private/toolchain:musl.bzl", "musl_tools")
"""

_MUSL_BUILD = """
musl_tools(
    name = "musl_tools",
    srcs = [
        ":bin",
        "{config}",
    ] + glob([
        "{closure}/lib/**",
        "{libdir}/template-hsc.h",
        "{ghclib}/*.so*",
    ]),
    tools = {tools},
)
"""

_MINGW_CC_LOADS = """load("@rules_cc//cc/toolchains:cc_toolchain.bzl", "cc_toolchain")
load("@rules_haskell//haskell:cc_toolchain_config.bzl", "cc_toolchain_config")
"""

_MINGW_CC_BUILD = """
filegroup(
    name = "mingw",
    srcs = {mingw},
)

cc_toolchain(
    name = "cc-compiler-mingw64",
    all_files = ":mingw",
    ar_files = ":mingw",
    as_files = ":mingw",
    compiler_files = ":mingw",
    dwp_files = ":mingw",
    linker_files = ":mingw",
    objcopy_files = ":mingw",
    strip_files = ":mingw",
    supports_param_files = 0,
    toolchain_config = ":ghc_windows_mingw64_config",
    toolchain_identifier = "ghc_windows_mingw64",
)

cc_toolchain_config(name = "ghc_windows_mingw64_config", is_clang = True)
"""

_GMP_IMPORT = """cc_import(
    name = "gmp",
    shared_library = "{closure}/lib/libgmp.so.10",{static}
)
"""

_GMP_EMPTY = """cc_library(
    name = "gmp",
)
"""

LLVM_TOOLS = {
    "llc": "@llvm-project//llvm:llc",
    "opt": "@llvm-project//llvm:opt",
}

def llvm_toolchain_attrs(llvm_backend):
    """Returns the haskell_toolchain attributes that make GHC compile through llc and opt."""
    if not llvm_backend:
        return ""
    return "".join(["\n    {} = \"{}\",".format(name, tool) for name, tool in sorted(LLVM_TOOLS.items())])

def _lists_directories(host):
    """Returns whether Cabal actions list GHC's libdir as whole directories; not on a Windows host, where a symlink to a directory that is not downloaded yet can become a file link."""
    return host.exe_suffix != ".exe"

def ghc_flag_attrs(cell, ghcversion_file = ""):
    """Returns the haskell_toolchain attributes that keep sandbox paths and the link time out of the GHC outputs of the target cell; ELF Cabal links drop debug sections, because Cabal strips GHC's link options only after the linker hashed them into the build id."""
    ghcopts = []
    cabalopts = []
    if cell.exe_suffix == ".exe":
        ghcopts.append(PE_LINK_FLAG)
        cabalopts.append("--ghc-option=" + PE_LINK_FLAG)
    if cell.ghc_libdir_triple.endswith("-linux"):
        cabalopts.append("--ghc-option=" + ELF_CABAL_LINK_FLAG)
    attrs = ""
    version_flag = ["[\"-ghcversion-file=\" + {}]".format(exec_path(ghcversion_file))] if ghcversion_file else []
    if version_flag or ghcopts:
        attrs += "\n    ghcopts = {},".format(" + ".join(version_flag + ([repr(ghcopts)] if ghcopts else [])))
    if cabalopts:
        attrs += "\n    cabalopts = {},".format(repr(cabalopts))
    return attrs

def _ghcversion_file(rctx, library_dir):
    """Returns the repository path of the rts ghcversion.h in library_dir."""
    found = [
        entry.basename
        for entry in rctx.path(library_dir).readdir()
        if entry.basename.startswith("rts-") and entry.get_child("include", "ghcversion.h").exists
    ]
    if len(found) != 1:
        fail("{} holds {} rts include dirs with ghcversion.h, not one".format(library_dir, len(found)))
    return "{}/{}/include/ghcversion.h".format(library_dir, found[0])

CC_TARGET_FLAGS = ["C compiler flags", "C++ compiler flags"]

def ghc_settings(source, cc_target = ""):
    """Returns the bindist lib/settings text with host programs replaced."""
    lines = []
    seen = []
    for line in source.split("\n"):
        stripped = line.lstrip("[,").strip()
        if not stripped.startswith("(\""):
            lines.append(line)
            continue
        key = stripped[2:stripped.index("\"", 2)]
        if key in SETTINGS:
            seen.append(key)
            if (key in BUNDLED_FLAGS and MINGW_ROOT in source) or (key in BUNDLED_TOOLS and (MINGW_ROOT in source or "\"$tooldir/" in stripped)):
                lines.append(line)
                continue
            value = "--target=" + cc_target if cc_target and key in CC_TARGET_FLAGS else SETTINGS[key]
            line = line[:line.index("(")] + "(" + repr(key) + ", " + repr(value) + ")"
        lines.append(line)
    missing = [key for key in SETTINGS if key not in seen]
    if missing:
        fail("GHC settings no longer carry " + ", ".join(missing))
    settings = "\n".join(lines)
    if host_path(settings):
        fail("GHC settings still name a host path:\n" + settings)
    return settings

DARWIN_SDK_PREFIX = "/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk/"

def drop_host_sdk_dirs(conf):
    """Returns the package .conf text without the lines that name the host macOS SDK."""
    lines = [line for line in conf.split("\n") if not line.strip().startswith(DARWIN_SDK_PREFIX)]
    return "\n".join(lines)

def closure_library_dirs(conf, closure):
    """Returns the package .conf text with the closure lib directory added to its library dirs."""
    entry = "${pkgroot}/../" + closure + "/lib"
    out = []
    found = 0
    for line in conf.split("\n"):
        if line.startswith("library-dirs:") or line.startswith("dynamic-library-dirs:"):
            field, _, value = line.partition(":")
            if entry not in value:
                line = field + ": " + entry + " " + value.strip()
            found += 1
        out.append(line)
    if found != 2:
        fail("package registration has no library-dirs and dynamic-library-dirs pair")
    return "\n".join(out)

def links_extra_libraries(conf):
    """Returns whether the package .conf text names any extra libraries."""
    return len([line for line in conf.split("\n") if line.startswith("extra-libraries:")]) > 0

def _execute(rctx, arguments, **kwargs):
    result = rctx.execute(arguments, environment = {"LANG": "C"}, **kwargs)
    if result.return_code != 0:
        fail("{} failed ({}):\n{}{}".format(arguments[0], result.return_code, result.stdout, result.stderr))
    return result

def _gmp_registration(rctx):
    confs = [entry for entry in rctx.path(LIBDIR + "/package.conf.d").readdir() if entry.basename.startswith(GMP_PACKAGE + "-")]
    if len(confs) != 1:
        fail("GHC ships no single {} registration".format(GMP_PACKAGE))
    conf = confs[0]
    rctx.file(conf, closure_library_dirs(rctx.read(conf), CLOSURE_DIR), executable = False)

def _files_under(root):
    pending = [root]
    found = []
    for _ in range(100000):
        if not pending:
            break
        directory = pending.pop()
        for entry in directory.readdir():
            if entry.is_dir:
                pending.append(entry)
            else:
                found.append(str(entry))
    if pending:
        fail("{} directory tree is deeper than expected".format(root))
    return found

def _drop_import_libs(rctx):
    root = rctx.path("mingw")
    if not root.exists:
        fail("Windows bindist ships no mingw directory")
    for path in dropped_import_libs(_files_under(root)):
        rctx.delete(path)

_STAGED_REGISTRATIONS = "dx_registrations"

def _conf_files(rctx):
    return sorted([entry for entry in rctx.path(LIBDIR + "/package.conf.d").readdir() if entry.basename.endswith(".conf")], key = lambda entry: entry.basename)

def _move_registrations_to_cache(rctx, ghc_pkg):
    """Returns the parsed registrations of the global package database, whose package.cache lists them in an order that does not depend on the file system and has no .conf files that ghc-pkg would compare its modification time with."""
    confs = _conf_files(rctx)
    packages = [package_conf(rctx.read(conf)) for conf in confs]
    staged = [rctx.path(_STAGED_REGISTRATIONS + "/" + conf.basename) for conf in confs]
    for conf, moved in zip(confs, staged):
        rctx.rename(conf, moved)
    _execute(rctx, ghc_pkg + ["recache", "--global"])
    for conf in staged:
        _execute(rctx, ghc_pkg + ["register", "--global", "--force", str(conf)])
        for written in _conf_files(rctx):
            rctx.delete(written)
    rctx.delete(_STAGED_REGISTRATIONS)
    return packages

def _package_imports(rctx, packages):
    header_dirs, library_dirs = package_dirs(packages, LIBDIR)
    headers = {}
    for directory in header_dirs:
        root = rctx.path(directory)
        if root.exists:
            headers[directory] = sorted([path[len(str(root)) + 1:] for path in _files_under(root) if path.endswith(".h")])
    files = {}
    for directory in library_dirs:
        root = rctx.path(directory)
        if root.exists:
            files[directory] = sorted([entry.basename for entry in root.readdir()])
    return package_imports(packages, LIBDIR, headers, files)

MUSL_CONFIG = "dx_ghc_musl.json"

MUSL_TOOL_ARGS = {
    "ghc": ["-B{root}/" + LIBDIR, "-pgmL{bin}/unlit", "-pgmi{bin}/ghc-iserv"],
    "ghc-iserv": [],
    "ghc-iserv-dyn": [],
    "ghc-iserv-prof": [],
    "ghc-pkg": ["--global-package-db={root}/" + LIBDIR + "/package.conf.d"],
    "haddock": ["-B{root}/" + LIBDIR, "--optghc=-pgmL{bin}/unlit", "--optghc=-pgmi{bin}/ghc-iserv"],
    "hp2ps": [],
    "hpc": [],
    "hsc2hs": ["--template={root}/" + LIBDIR + "/template-hsc.h"],
    "runghc": ["-f", "{bin}/ghc"],
    "runhaskell": ["-f", "{bin}/ghc"],
    "unlit": [],
}

HOST_CXX_LIBRARY_DIR = "/usr/lib/gcc/"

def musl_config(cell, library_dir):
    """Returns the dx ghc_musl config of one musl cell whose bindist libraries are in library_dir."""
    return {
        "library_path": [CLOSURE_DIR + "/lib", library_dir],
        "loader": CLOSURE_DIR + "/lib/" + cell.loader,
        "tools": MUSL_TOOL_ARGS,
    }

def musl_argv(config, root, bin, name):
    """Returns the argv dx ghc_musl runs for one tool of the repository at root."""
    return [
        root + "/" + config["loader"],
        "--library-path",
        ":".join([root + "/" + directory for directory in config["library_path"]]),
        root + "/bin/" + name,
    ] + [arg.replace("{root}", root).replace("{bin}", bin) for arg in config["tools"][name]]

def host_cxx_library_dirs(conf, closure):
    """Returns the package .conf text with the host gcc library dirs replaced by the closure lib directory."""
    out = []
    for line in conf.split("\n"):
        field, sep, value = line.partition(":")
        if sep and HOST_CXX_LIBRARY_DIR in value:
            line = field + ": " + " ".join(["${pkgroot}/../" + closure + "/lib" if word.startswith(HOST_CXX_LIBRARY_DIR) else word for word in value.split(" ") if word])
        out.append(line)
    return "\n".join(out)

def llvm_cxx_library(conf):
    """Returns the package .conf text with GNU's C++ library replaced by linker options for LLVM's, which GHC's own loader skips."""
    out = []
    for line in conf.split("\n"):
        field, _, value = line.partition(":")
        if field == "extra-libraries" and value.strip() == "stdc++":
            line = "ld-options: \"-Wl,-lc++\" \"-Wl,-lc++abi\" \"-Wl,-lunwind\""
        out.append(line)
    return "\n".join(out)

def _apk_closure(rctx, cell):
    for package in cell.apks:
        scratch = "_apks/" + package.package
        fetch_pinned(
            rctx,
            urls = package.url,
            sha256 = package.sha256,
            canonical_id = package.url,
            output = scratch,
            type = "tar.gz",
        )
        for soname, path in package.libraries.items():
            source = rctx.path(scratch + "/" + path)
            if not source.exists:
                fail("{} does not ship {}".format(package.url, path))
            rctx.rename(source.realpath, CLOSURE_DIR + "/lib/" + soname)
    rctx.delete("_apks")
    for alias, target in cell.loader_aliases.items():
        rctx.symlink(CLOSURE_DIR + "/lib/" + target, CLOSURE_DIR + "/lib/" + alias)

def _musl_config(rctx, cell, library_dir):
    if not rctx.path(LIBDIR + "/template-hsc.h").exists:
        fail("musl bindist ships no {}/template-hsc.h".format(LIBDIR))
    for name in MUSL_TOOL_ARGS:
        if not rctx.path("bin/" + name).exists:
            fail("musl bindist ships no bin/" + name)
    config = musl_config(cell, library_dir)
    rctx.file(MUSL_CONFIG, json.encode(config), executable = False)
    return config

def _extract_filtered(rctx, host, pin, output, filters):
    bsdtar = rctx.path(BSDTAR[host.host])
    rctx.watch(bsdtar)
    archive = ARCHIVE_DIR + "/ghc"
    fetch_pin(rctx, pin, download_as = archive)
    rctx.file(output + "/.dx_extract", "", executable = False)
    arguments = [bsdtar, "-xf", archive, "-C", output, "--strip-components", str(len(pin.strip_prefix.split("/")))]
    for flag, path in filters:
        arguments += [flag, pin.strip_prefix + "/" + path]
    _execute(rctx, arguments)
    rctx.delete(output + "/.dx_extract")
    rctx.delete(ARCHIVE_DIR)

def _library_dir(rctx, cell):
    return LIBDIR + "/" + ghc_library_dir_name([entry.basename for entry in rctx.path(LIBDIR).readdir()], cell, rctx.attr.version)

def _cross_libdir(rctx, host, target):
    keep = ghc_library_dir_name([entry.basename for entry in rctx.path(LIBDIR).readdir()], host, rctx.attr.version)
    _extract_filtered(rctx, host, target.ghc, TARGET_DIR, [("--include", LIBDIR), ("--exclude", LIBDIR + "/" + keep)])
    dropped, taken = cross_libdir_moves(
        [entry.basename for entry in rctx.path(LIBDIR).readdir()],
        [entry.basename for entry in rctx.path(TARGET_DIR + "/" + LIBDIR).readdir()],
        host,
        rctx.attr.version,
    )
    for name in dropped:
        rctx.delete(LIBDIR + "/" + name)
    for name in taken:
        rctx.rename(TARGET_DIR + "/" + LIBDIR + "/" + name, LIBDIR + "/" + name)
    rctx.delete(TARGET_DIR)

def _runtime_closure(rctx, cell, closure):
    library_dir = _library_dir(rctx, cell)
    deb_closure(rctx, runtime_urls, cell.runtime, closure)
    rctx.symlink(closure + "/lib/libgmp.so.10", closure + "/lib/libgmp.so")
    for package in cell.runtime:
        for soname in package.libraries:
            rctx.symlink(closure + "/lib/" + soname, library_dir + "/" + soname)

def _ghc_repo_impl(rctx):
    host = decode_cell(rctx.attr.cell)
    cell = decode_cell(rctx.attr.target) if rctx.attr.target else host
    if not cell_matches_host(host, rctx.os.name, rctx.os.arch):
        rctx.file("REPO.bazel", "")
        rctx.file("BUILD.bazel", stub_build(host, cell, rctx.attr.llvm_backend, rctx.attr.version))
        return rctx.repo_metadata(reproducible = True)
    if rctx.attr.target:
        _extract_filtered(rctx, host, host.ghc, ".", [("--exclude", path) for path in GHC_DROPPED_PATHS])
    else:
        fetch_pin(
            rctx,
            host.ghc,
            strip_prefix = host.ghc.strip_prefix,
        )
    fetch_pin(
        rctx,
        host.cabal,
        output = "cabal",
    )
    for path in GHC_DROPPED_PATHS:
        rctx.delete(path)
    if rctx.attr.target:
        _cross_libdir(rctx, host, cell)
        if host.runtime:
            _runtime_closure(rctx, host, HOST_CLOSURE_DIR)
    for path in unused_profiling_files(_files_under(rctx.path(LIBDIR)), static = bool(rctx.attr.profiling_repo)):
        rctx.delete(path)
    apks = getattr(cell, "apks", [])
    if apks:
        _apk_closure(rctx, cell)
    if cell.runtime:
        _runtime_closure(rctx, cell, CLOSURE_DIR)
    library_dir = _library_dir(rctx, cell)
    rctx.file(LIBDIR + "/settings", ghc_settings(rctx.read(LIBDIR + "/settings"), rctx.attr.cc_target), executable = False)
    if cell.runtime or apks:
        _gmp_registration(rctx)
    if getattr(cell, "gmp_license", False):
        rctx.file(CLOSURE_DIR + "/licenses/gmp", rctx.read(rctx.attr._gmp_license), executable = False)
    if host.exe_suffix == ".exe":
        _drop_import_libs(rctx)
    for entry in _conf_files(rctx):
        conf = rctx.read(entry)
        stripped = host_cxx_library_dirs(drop_host_sdk_dirs(conf), CLOSURE_DIR)
        if apks and links_extra_libraries(stripped):
            stripped = closure_library_dirs(stripped, CLOSURE_DIR)
        if cell.host.startswith("linux_"):
            stripped = llvm_cxx_library(stripped)
        if stripped != conf:
            rctx.file(entry, stripped, executable = False)
    if apks:
        config = _musl_config(rctx, cell, library_dir)
        bin_dir = rctx.path("bin")
        ghc_pkg = musl_argv(config, str(bin_dir.dirname), str(bin_dir), "ghc-pkg")
        ghc = musl_argv(config, str(bin_dir.dirname), str(bin_dir), "ghc")
    else:
        ghc_pkg = ["bin/ghc-pkg" + host.exe_suffix]
        ghc = ["bin/ghc" + host.exe_suffix]
    packages = _move_registrations_to_cache(rctx, ghc_pkg)
    version = _execute(rctx, ghc + ["--numeric-version"]).stdout.strip()
    if version != rctx.attr.version:
        fail("GHC bindist reports {}, not {}".format(version, rctx.attr.version))
    mingw_cc = getattr(cell, "mingw_cc", False)
    if mingw_cc and not rctx.path("mingw/bin/clang.exe").exists:
        fail("Windows bindist ships no mingw/bin/clang.exe")
    rctx.file(VERSION_FILE, rctx.attr.version + "\n")
    rctx.file("REPO.bazel", "")
    shipped = boot_packages(packages)
    if shipped != cell.boot_packages:
        fail("the GHC bindist of {} does not ship the boot_packages of haskell/pins.json, but:\n{}".format(cell.host, json.encode_indent(shipped, indent = "  ")))
    imports = _package_imports(rctx, packages)
    libdir_directories = [LIBDIR, CLOSURE_DIR] + ([HOST_CLOSURE_DIR] if rctx.attr.target and host.runtime else [])
    rctx.file("BUILD.bazel", _GHC_BUILD.format(
        cc = _MINGW_CC_BUILD.format(mingw = 'glob(["mingw/**"])') if mingw_cc else "",
        cc_loads = _MINGW_CC_LOADS if mingw_cc else "",
        closure = CLOSURE_DIR,
        cross_compile = host != cell,
        exe_suffix = host.exe_suffix,
        ghc_exe = "srcs = [\":musl_tools\"],\n    output_group = \"ghc\"," if apks else "srcs = [\"bin/ghc{}\"],".format(host.exe_suffix),
        gmp = (_GMP_IMPORT if cell.runtime or apks else _GMP_EMPTY).format(
            closure = CLOSURE_DIR,
            static = "\n    static_library = \"{}/lib/libgmp.a\",".format(CLOSURE_DIR) if apks else "",
        ),
        libdir_directories = "\n    libdir_directories = {},".format(repr(libdir_directories)) if _lists_directories(host) else "",
        libdir_globs = repr([directory + "/**" for directory in libdir_directories]),
        library_globs = repr([directory + "/**/" + pattern for directory in libdir_directories for pattern in ["*.so", "*.so.*", "*.dylib", "*.dll"]]),
        libraries = imports.build,
        llvm = llvm_toolchain_attrs(rctx.attr.llvm_backend),
        ghc_flags = ghc_flag_attrs(cell, _ghcversion_file(rctx, library_dir)),
        locale = host.locale,
        mingw = " + [\":mingw\"]" if mingw_cc else "",
        musl = _MUSL_BUILD.format(
            closure = CLOSURE_DIR,
            config = MUSL_CONFIG,
            ghclib = library_dir,
            libdir = LIBDIR,
            tools = repr(sorted(MUSL_TOOL_ARGS.keys())),
        ) if apks else "",
        musl_loads = _MUSL_LOADS if apks else "",
        profiling_aliases = profiling_aliases(rctx.attr.profiling_repo) if rctx.attr.profiling_repo else "",
        suffix = _WITHOUT_PROFILING if rctx.attr.profiling_repo else "",
        tools = "musl_tools" if apks else "bin",
        toolchain_libraries = repr(imports.libraries),
        fully_static_link = bool(apks),
        static_runtime = cell.exe_suffix == ".exe",
        version = rctx.attr.version,
        version_file = VERSION_FILE,
    ))
    return rctx.repo_metadata(reproducible = True)

ghc_repo = repository_rule(
    implementation = _ghc_repo_impl,
    doc = "Acquires one relocatable GHC bindist plus its native runtime closure; with `target`, the host bindist's executables over the target bindist's libraries.",
    attrs = {
        "cell": attr.string(mandatory = True, doc = "JSON of the host cell, from cell_pin."),
        "target": attr.string(doc = "JSON of the target cell of a cross toolchain, from cell_pin."),
        "cc_target": attr.string(doc = "C compiler target triple of a cross toolchain."),
        "llvm_backend": attr.bool(doc = "Whether GHC compiles through llc and opt instead of its native code generator."),
        "profiling_repo": attr.string(doc = "Name of the repository of the same GHC with its static profiling files, whose toolchain and compiler `dbg` builds use; without it this repository keeps those files."),
        "version": attr.string(mandatory = True, doc = "GHC version of the bindists."),
        "_gmp_license": attr.label(default = Label("//haskell/private/toolchain:lgpl-3.0.txt")),
    },
)
