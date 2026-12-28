"""OCaml toolchain pin and acquisition tests."""

load("@dx_langs//:langs.bzl", "LANGS")
load("@dx_pins_data//:dx_ocaml.bzl", "DATA")
load("//core/testing:build_text.bzl", "build_targets")
load("//core/testing:defs.bzl", "expect_contains", "expect_equal", "load_tests")
load("//ocaml/private/toolchain:archives.bzl", "conda_stem", "copied_softlink_paths", "decode_packages", "installed_paths", "placeholder_files", "relative_prefix", "release_header", "relocated")
load("//ocaml/private/toolchain:ocaml.bzl", "dist_program", "msvc_assembler", "native_cc_env", "runtime_lib_globs")
load("//ocaml/private/toolchain:opam.bzl", "native_package_error", "native_packages", "no_cc_libs_reason", "pick_annotation", "unbuilt_message", "with_builtin_dune")
load("//ocaml/private/toolchain:pins.bzl", "OCAML_CELLS", "OCAML_VERSION")
load("//ocaml/private/toolchain:repos.bzl", "bytecode_fallback_build", "dist_repository_name", "dune_package_build", "hub_build", "unbuilt_package_build")

visibility("private")

def _file(path):
    dirname, _, basename = path.rpartition("/")
    return struct(basename = basename, dirname = dirname, path = path)

def _native(package, hub = "opam", cc_libs = {}):
    return struct(cc_libs = cc_libs, hub = hub, package = package)

def _module(hubs, native, is_root = False):
    return struct(is_root = is_root, tags = struct(lock = [struct(name = hub) for hub in hubs], native_package = native))

def _native_error(*native):
    error = native_package_error(
        [_module(["opam"], native, is_root = True), _module(["dep"], [_native("missing", "nowhere")])],
        {"dep": {"ssl": None}, "opam": {"cmdliner": no_cc_libs_reason(struct(build_file = "//:x"), False), "ocamlfind": no_cc_libs_reason(None, True), "ssl": no_cc_libs_reason(None, False)}},
    )
    return error[0] if error else None

def _locked(name, extra):
    return with_builtin_dune({"extra": extra, "name": name, "version": "1.14"})

def _checks():
    registered = LANGS["ocaml"]["toolchains"]
    bytecode = {extra["name"]: extra["platforms"] for extra in registered["extra"]}
    hub = build_targets(hub_build())
    linux = OCAML_CELLS["linux_x86_64"]
    ocaml = [p for p in linux.packages if p.name == "ocaml"][0]
    zarith = _locked("zarith", {"opam_manual": True})
    macos = {p.name: p for p in OCAML_CELLS["macos_arm64"].packages}
    return [
        expect_equal("every cell with native code has a registered native toolchain", sorted(registered["platforms"]), sorted([name for name, cell in OCAML_CELLS.items() if "sys" in cell.emitters])),
        expect_equal("the native limit names the cells with native code", sorted(LANGS["ocaml"]["limits"]["ocaml_native"]["platforms"]), sorted(registered["platforms"])),
        expect_equal("every cell has both registered bytecode toolchains", bytecode, {name: sorted([cell for cell, spec in OCAML_CELLS.items() if "vm" in spec.emitters]) for name in ["bytecode", "vm"]}),
        expect_equal(
            "a cell without native code runs the bytecode compiler",
            [dist_program("ocamlc", True, False), dist_program("ocamlc", True, True), dist_program("ocamlc", False, True)],
            ["bin/ocamlc.opt", "bin/ocamlc.opt.exe", "bin/ocamlc.exe"],
        ),
        expect_equal(
            "only a bytecode compiler stages the ocamlrun it starts",
            [glob for glob in runtime_lib_globs(False, True) if glob not in runtime_lib_globs(True, True)],
            ["bin/ocamlrun-*.exe"],
        ),
        expect_equal("the dist rule gets every package field", [name for name, cell in OCAML_CELLS.items() if decode_packages(json.encode(cell.packages)) != cell.packages], []),
        expect_equal("linux emitters", linux.emitters, ["sys", "vm"]),
        expect_equal("cell repositories are named after the hub", dist_repository_name("linux_x86_64"), "dx_ocaml_toolchains__linux_x86_64"),
        expect_equal("stdlib_cmis falls back to the empty none filegroup", [hub["stdlib_cmis"].kwargs["actual"].args[0]["//conditions:default"], hub["none"].kind, hub["none"].kwargs.get("srcs", [])], [":none", "filegroup", []]),
        expect_equal("the hub holds no toolchain", [name for name, call in hub.items() if call.kind == "toolchain"], []),
        expect_equal("linux packages", sorted([p.name for p in linux.packages]), ["ocaml", "zstd", "zstd-static"]),
        expect_contains("ocaml package names the version", ocaml.archive.urls[0], "ocaml_linux-64-" + OCAML_VERSION + "-"),
        expect_contains("the stdlib source archive is the pinned OCaml", DATA["archives"]["dx_ocaml_src"]["urls"][0], "ocaml-" + OCAML_VERSION + ".tar.gz"),
        expect_equal("macos packages", sorted(macos.keys()), ["ocaml", "zstd", "zstd-static"]),
        expect_contains("macos zstd version", macos["zstd"].archive.urls[0], "/zstd-1.5.7-"),
        expect_contains("macos zstd-static matches the zstd version", macos["zstd-static"].archive.urls[0], "/zstd-static-1.5.7-"),
        expect_equal(
            "native C environment names every tool and puts only the driver directory on PATH",
            native_cc_env("clang", "as-clang", "ld-clang", "llvm-ar", "bin/tc_cc", lib = "ext/dist/lib"),
            {
                "CONDA_OCAML_AR": "llvm-ar",
                "CONDA_OCAML_AS": "as-clang -x assembler -c",
                "CONDA_OCAML_CC": "clang",
                "CONDA_OCAML_MKDLL": "ld-clang -shared",
                "CONDA_OCAML_MKEXE": "ld-clang",
                "DX_OCAML_LIB": "ext/dist/lib",
                "PATH": "bin/tc_cc",
            },
        ),
        expect_equal(
            "macOS links plugins against the host executable and archives through libtool",
            native_cc_env("clang", "as-clang", "ld-clang", "x/libtool", "bin/tc_cc", macos = True, macos_minimum_os = "14.0", link_env = {"LLVM_CLANGXX": "x/clang++"}),
            {
                "CONDA_OCAML_AR": "conda-ocaml-ar",
                "CONDA_OCAML_AS": "as-clang -x assembler -c",
                "CONDA_OCAML_CC": "clang",
                "CONDA_OCAML_MKDLL": "ld-clang -shared -undefined dynamic_lookup",
                "CONDA_OCAML_MKEXE": "ld-clang",
                "DX_OCAML_LIBTOOL": "x/libtool",
                "LLVM_CLANGXX": "x/clang++",
                "MACOSX_DEPLOYMENT_TARGET": "14.0",
                "PATH": "bin/tc_cc",
            },
        ),
        expect_equal(
            "lld links executables and shared objects",
            native_cc_env("clang", "as-clang", "ld-clang", "llvm-ar", "bin/tc_cc", lld = True),
            {
                "CONDA_OCAML_AR": "llvm-ar",
                "CONDA_OCAML_AS": "as-clang -x assembler -c",
                "CONDA_OCAML_CC": "clang",
                "CONDA_OCAML_MKDLL": "ld-clang -shared -fuse-ld=lld",
                "CONDA_OCAML_MKEXE": "ld-clang -fuse-ld=lld",
                "PATH": "bin/tc_cc",
            },
        ),
        expect_equal(
            "shared objects link through their own linker line",
            native_cc_env("clang", "as-clang", "ld-clang -pie", "llvm-ar", "bin/tc_cc", dll_linker = "ld-clang"),
            {
                "CONDA_OCAML_AR": "llvm-ar",
                "CONDA_OCAML_AS": "as-clang -x assembler -c",
                "CONDA_OCAML_CC": "clang",
                "CONDA_OCAML_MKDLL": "ld-clang -shared",
                "CONDA_OCAML_MKEXE": "ld-clang -pie",
                "PATH": "bin/tc_cc",
            },
        ),
        expect_equal(
            "macOS links through lld after the plugin flags",
            native_cc_env("clang", "as-clang", "ld-clang", "x/libtool", "bin/tc_cc", macos = True, lld = True),
            {
                "CONDA_OCAML_AR": "conda-ocaml-ar",
                "CONDA_OCAML_AS": "as-clang -x assembler -c",
                "CONDA_OCAML_CC": "clang",
                "CONDA_OCAML_MKDLL": "ld-clang -shared -undefined dynamic_lookup -fuse-ld=lld",
                "CONDA_OCAML_MKEXE": "ld-clang -fuse-ld=lld",
                "DX_OCAML_LIBTOOL": "x/libtool",
                "PATH": "bin/tc_cc",
            },
        ),
        expect_equal(
            "macOS asks a linker that knows the flag for a reproducible output",
            native_cc_env("clang", "as-clang", "ld-clang", "x/libtool", "bin/tc_cc", macos = True, reproducible = True),
            {
                "CONDA_OCAML_AR": "conda-ocaml-ar",
                "CONDA_OCAML_AS": "as-clang -x assembler -c",
                "CONDA_OCAML_CC": "clang",
                "CONDA_OCAML_MKDLL": "ld-clang -shared -undefined dynamic_lookup -Wl,-reproducible",
                "CONDA_OCAML_MKEXE": "ld-clang -Wl,-reproducible",
                "DX_OCAML_LIBTOOL": "x/libtool",
                "PATH": "bin/tc_cc",
            },
        ),
        expect_equal(
            "a Windows package installs only what lies below Library",
            installed_paths([{"_path": "Library/bin/ocamlrun.exe"}, {"_path": "etc/conda/activate.d/x.bat"}], True),
            [{"_path": "bin/ocamlrun.exe"}],
        ),
        expect_equal("a Unix package installs every path", installed_paths([{"_path": "bin/ocamlrun"}], False), [{"_path": "bin/ocamlrun"}]),
        expect_equal(
            "a Windows build prefix is replaced in both spellings",
            relocated("C:\\p/Library/lib\nC:\\p\\Library\\lib\n", "C:\\p", "lib/ocaml/ld.conf", True),
            "../../lib\n../..\\lib\n",
        ),
        expect_equal(
            "a debug build of a stub does not select the debug runtime",
            release_header("#ifdef DEBUG\n#if defined(A) && !defined(DEBUG)\n#ifdef DEBUGGER\n"),
            "#ifdef CAML_DEBUG_RUNTIME\n#if defined(A) && !defined(CAML_DEBUG_RUNTIME)\n#ifdef DEBUGGER\n",
        ),
        expect_equal("a Unix build prefix is replaced", relocated("/p/lib\n", "/p", "lib/ocaml/ld.conf", False), "../../lib\n"),
        expect_equal(
            "ml64 and its runtime are found under either spelling of the host directory",
            [
                [f.path for f in msvc_assembler([_file("vc/bin/" + path) for path in [host + "/x64/ml64.exe", host + "/x64/vcruntime140.dll", host + "/x64/cl.exe", host + "/arm64/ml64.exe", "Hostarm64/x64/ml64.exe"]])]
                for host in ["Hostx64", "HostX64"]
            ],
            [
                ["vc/bin/" + host + "/x64/ml64.exe", "vc/bin/" + host + "/x64/vcruntime140.dll"]
                for host in ["Hostx64", "HostX64"]
            ],
        ),
        expect_equal("conda stem", conda_stem("https://x/linux-64/zstd-1.5.7-h_7.conda"), "zstd-1.5.7-h_7"),
        expect_equal("root files keep a dot prefix", relative_prefix("ld.conf"), "."),
        expect_equal("nested files climb to the root", relative_prefix("lib/ocaml/ld.conf"), "../.."),
        expect_equal(
            "placeholder files split by mode",
            placeholder_files([
                {"_path": "b", "prefix_placeholder": "/p", "file_mode": "binary"},
                {"_path": "t", "prefix_placeholder": "/p"},
                {"_path": "n"},
            ], "text"),
            ["t"],
        ),
        expect_equal(
            "softlinks are copied, except the short name of an .opt program",
            copied_softlink_paths([
                {"_path": "bin/ocamlc", "path_type": "softlink"},
                {"_path": "bin/ocamlc.opt", "path_type": "hardlink"},
                {"_path": "bin/ocamlrun", "path_type": "softlink"},
                {"_path": "lib/libzstd.so.1", "path_type": "softlink"},
                {"_path": "lib/libzstd.so.1.5.7", "path_type": "hardlink"},
                {"_path": "info"},
            ]),
            ["bin/ocamlrun", "lib/libzstd.so.1"],
        ),
        expect_contains("dune package build leaves out names that are no labels", dune_package_build("a", ["a"], "//d", "//r:d.bzl"), "\"**/*:*\", \"**/*:*/**\""),
        expect_contains("dune package build passes hub deps", dune_package_build("a", ["a"], "//d", "//r:d.bzl", ["//b"]), "deps = [\"//b\"]"),
        expect_contains("dune package build names the libraries", dune_package_build("a-b", ["a_b", "unix/a_unix"], "//d", "//r:d.bzl"), "libraries = [\"a_b\", \"unix/a_unix\"]"),
        expect_equal(
            "a cell without native code uses the hand-written build",
            build_targets(bytecode_fallback_build("a", "", "", ["//:arm"]))["a"].kwargs["actual"].args[0],
            {"//:arm": ":a_by_hand", "//conditions:default": ":a_dune"},
        ),
        expect_equal("afl-persistent default", str(pick_annotation("afl-persistent", {}).build_file), str(Label("//ocaml/private:afl-persistent.BUILD.bazel"))),
        expect_equal("cmdliner default", str(pick_annotation("cmdliner", {}).build_file), str(Label("//ocaml/private:cmdliner.BUILD.bazel"))),
        expect_equal("crowbar default", str(pick_annotation("crowbar", {}).build_file), str(Label("//ocaml/private:crowbar.BUILD.bazel"))),
        expect_equal("consumer annotation replaces the default", pick_annotation("crowbar", {"crowbar": struct(build_file = "x")}).build_file, "x"),
        expect_equal("unknown package has no annotation", pick_annotation("astring", {}), None),
        expect_contains("dune package build passes the C libraries", dune_package_build("a", ["a"], "//d", "//r:d.bzl", cc_libs = {"openssl": "@@openssl+//:ssl"}), "cc_libs = {\"openssl\": \"@@openssl+//:ssl\"}"),
        expect_equal(
            "a hub gets the C libraries of its own module and of the root module, which wins",
            {hub: {package: tag.cc_libs for package, tag in tags.items()} for hub, tags in native_packages([
                _module(["opam"], [_native("ssl", cc_libs = {"openssl": "root"}), _native("ssl", "dep", {"openssl": "root"})], is_root = True),
                _module(["dep"], [_native("ssl", "dep", {"openssl": "dep"}), _native("lz4", "dep", {"liblz4": "dep"}), _native("lz4", cc_libs = {"liblz4": "dep"})]),
            ]).items()},
            {"dep": {"lz4": {"liblz4": "dep"}, "ssl": {"openssl": "root"}}, "opam": {"ssl": {"openssl": "root"}}},
        ),
        expect_equal("C libraries for packages dune builds, in every hub", _native_error(_native("ssl"), _native("ssl", "dep")), None),
        expect_equal("C libraries for an unknown hub", _native_error(_native("ssl", "other")), "no opam.lock tag has the name other; found"),
        expect_equal("C libraries for an unlocked package", _native_error(_native("lwt")), "opam.native_package names lwt, which the lock of hub opam does not hold; found"),
        expect_equal("C libraries for an annotated package", _native_error(_native("cmdliner")), "opam.native_package cannot give cmdliner C libraries, because //:x builds it; found"),
        expect_equal("C libraries for a package without a dune build", _native_error(_native("ocamlfind")), "opam.native_package cannot give ocamlfind C libraries, because dune does not build it; found"),
        expect_contains("zarith gets a dune file with its locked version", zarith["extra"]["opam_dune"], "let version = \\\"1.14\\\""),
        expect_equal("dune builds zarith, so its dependents keep it", zarith["extra"].get("opam_manual"), None),
        expect_equal("a lock that already has a dune file for zarith keeps it", _locked("zarith", {"opam_dune": "x"})["extra"], {"opam_dune": "x"}),
        expect_contains("zarith without its C library names the tag to add", unbuilt_message(zarith, "deps", None, None), "opam.native_package(\n    cc_libs = {\"gmp\": \"@gmp//:gmp\"},\n    hub = \"deps\",\n    package = \"zarith\",\n)"),
        expect_equal("zarith with its C library builds", unbuilt_message(zarith, "deps", None, _native("zarith")), None),
        expect_contains("a package dune does not build names the annotation to add", unbuilt_message(_locked("ocamlfind", {"opam_manual": True}), "deps", None, None), "package = \"ocamlfind\""),
        expect_equal("an annotated package builds", unbuilt_message(_locked("ocamlfind", {"opam_manual": True}), "deps", struct(build_file = "x"), None), None),
        expect_equal("a dune package builds", unbuilt_message(_locked("ssl", {}), "deps", None, None), None),
        expect_contains("an unbuilt package fails with its message", unbuilt_package_build("ocamlfind", "say \"why\"\n"), "message = \"say \\\"why\\\"\\n\""),
    ]

ocaml_metadata_tests = load_tests(_checks)
