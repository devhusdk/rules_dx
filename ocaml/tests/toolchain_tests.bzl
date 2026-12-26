"""OCaml toolchain pin and acquisition tests."""

load("@dx_langs//:langs.bzl", "LANGS")
load("//core/testing:build_text.bzl", "build_targets")
load("//core/testing:defs.bzl", "expect_contains", "expect_equal", "load_tests")
load("//ocaml/private/toolchain:archives.bzl", "conda_stem", "decode_packages", "installed_paths", "placeholder_files", "relative_prefix", "relocated", "softlink_paths")
load("//ocaml/private/toolchain:ocaml.bzl", "dist_program", "msvc_assembler", "native_cc_env", "runtime_lib_globs")
load("//ocaml/private/toolchain:opam.bzl", "hub_annotations", "pick_annotation")
load("//ocaml/private/toolchain:pins.bzl", "OCAML_CELLS", "OCAML_VERSION")
load("//ocaml/private/toolchain:repos.bzl", "dist_repository_name", "dune_package_build", "hub_build")

visibility("private")

def _annotation(package, library):
    return struct(build_file = None, library = library, package = package, strip_prefix = "")

def _annotated_module(name, hubs, annotations, is_root = False):
    return struct(name = name, is_root = is_root, tags = struct(annotation = annotations, lock = [struct(name = hub) for hub in hubs]))

def _file(path):
    dirname, _, basename = path.rpartition("/")
    return struct(basename = basename, dirname = dirname, path = path)

def _checks():
    root_astring = _annotation("astring", "root")
    dep_fmt = _annotation("fmt", "dep")
    registered = LANGS["ocaml"]["toolchains"]
    bytecode = {extra["name"]: extra["platforms"] for extra in registered["extra"]}
    hub = build_targets(hub_build())
    linux = OCAML_CELLS["linux_x86_64"]
    ocaml = [p for p in linux.packages if p.name == "ocaml"][0]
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
            "only softlink entries are materialized",
            softlink_paths([
                {"_path": "lib/libzstd.so.1", "path_type": "softlink"},
                {"_path": "lib/libzstd.so.1.5.7", "path_type": "hardlink"},
                {"_path": "info"},
            ]),
            ["lib/libzstd.so.1"],
        ),
        expect_contains("dune package build passes hub deps", dune_package_build("a", "a", "//d", "//r:d.bzl", ["b"]), "deps = [\"//b\"]"),
        expect_contains("dune package build names the library", dune_package_build("a-b", "a_b", "//d", "//r:d.bzl"), "library = \"a_b\""),
        expect_equal("afl-persistent default", [str(pick_annotation("afl-persistent", {}).build_file), pick_annotation("afl-persistent", {}).strip_prefix], [str(Label("//ocaml/private:afl-persistent.BUILD.bazel")), "ocaml-afl-persistent-1.4"]),
        expect_equal("cmdliner default", [str(pick_annotation("cmdliner", {}).build_file), pick_annotation("cmdliner", {}).strip_prefix], [str(Label("//ocaml/private:cmdliner.BUILD.bazel")), ""]),
        expect_equal("crowbar default", [str(pick_annotation("crowbar", {}).build_file), pick_annotation("crowbar", {}).strip_prefix], [str(Label("//ocaml/private:crowbar.BUILD.bazel")), ""]),
        expect_equal("consumer annotation replaces the default", pick_annotation("crowbar", {"crowbar": struct(build_file = "x", library = "", strip_prefix = "")}).build_file, "x"),
        expect_equal("unknown package has no annotation", pick_annotation("astring", {}), None),
        expect_equal(
            "a dependency annotates only its own hubs and the root replaces it there",
            hub_annotations([
                _annotated_module("app", ["app_hub"], [root_astring], is_root = True),
                _annotated_module("dep", ["dep_hub"], [_annotation("astring", "dep"), dep_fmt]),
            ]),
            {"app_hub": {"astring": root_astring}, "dep_hub": {"astring": root_astring, "fmt": dep_fmt}},
        ),
    ]

ocaml_metadata_tests = load_tests(_checks)
