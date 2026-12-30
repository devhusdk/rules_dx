"""The rules_dx tools a release ships prebuilt, and how a consumer finds each one."""

load("//core/modules:lock_tools.bzl", "LOCK_TOOLS")
load("//core/modules:platforms.bzl", "EMULATED_BY", "GLIBC_FLOOR", "HOST_PLATFORMS", "PLATFORMS")
load("//core/modules:versions.bzl", "ERROR_PRONE_JVM_FLAGS", "JVM_CHECK_FLAGS", "JVM_HOST_FLAGS", "PYTHON_VERSION", "SHORT_RUN_JVM_FLAGS")

visibility(["//cli/...", "//core/quality", "//core/quality/tools/python_bundle", "//d/private/toolchain", "//deploy/private/release", "//julia/private/runtime", "//tools/ci", "//tools/prebuilt", "//tools/testing/subcommands"])

RELEASE_HOSTS = sorted([PLATFORMS[name]["names"]["release"] for name in HOST_PLATFORMS])

def _tool(name, source, asset = None, role = "exec", platforms = HOST_PLATFORMS, fallbacks = EMULATED_BY, main_class = "", library = "", jvm_flags = [], prebuilt = False, notice = False, licenses = [], job = "cell", host = ""):
    """One TOOLS entry; the asset defaults to dx-<name>-{os}-{cpu}; a prebuilt tool takes its pins from prebuilt.json, every other tool from the version release; notice ships the licence texts of its crates next to it, licenses are the labels of licence texts a release ships once; job is the release job that builds it; host is the platform key that builds every platform of the tool, by default each platform builds its own."""
    return struct(
        host = host,
        job = job,
        jvm_flags = jvm_flags,
        licenses = licenses,
        notice = notice,
        prebuilt = prebuilt,
        asset = asset or "dx-" + name.replace("_", "-") + "-{os}-{cpu}",
        role = role,
        platforms = platforms,
        fallbacks = fallbacks,
        source = source,
        member = "",
        main_class = main_class,
        library = library,
    )

_EXEC_NATIVE_PLATFORMS = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_x86_64"]

_OCAML = ["linux_arm64", "linux_x86_64", "macos_arm64"]

_LDC = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_x86_64"]

_HASKELL = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_x86_64"]

_JULIA = ["linux_arm64", "linux_x86_64"]

def _jar(name, source, main_class, jvm_flags = [], prebuilt = False):
    return _tool(name, source, asset = "dx-" + name.replace("_", "-") + "-any.jar", platforms = ["any"], fallbacks = {}, main_class = main_class, jvm_flags = jvm_flags, prebuilt = prebuilt, job = "jars")

def _jar_library(name, source):
    return _jar(name, source, main_class = "", prebuilt = True)

def _library(name, file, source, ext = ".dll", role = "exec", platforms = ["windows_arm64"], fallbacks = {}, host = ""):
    return _tool(name, source, asset = "dx-" + name.replace("_", "-") + "-{os}-{cpu}" + ext, role = role, platforms = platforms, fallbacks = fallbacks, library = file, prebuilt = True, host = host)

_PYTHON_SOURCE = "@rules_dx//core/quality/tools/python:"

PYTHON_BUNDLE_TOOLS = {
    "ansible_lint_tool": struct(launcher = "ansible_lint", source = _PYTHON_SOURCE + "ansible_lint_tool"),
    "cfn_lint": struct(launcher = "cfn_lint", source = _PYTHON_SOURCE + "cfn_lint"),
    "cmakelint": struct(launcher = "cmakelint", source = _PYTHON_SOURCE + "cmakelint"),
    "djlint": struct(launcher = "djlint", source = _PYTHON_SOURCE + "djlint"),
    "docstrfmt": struct(launcher = "docstrfmt", source = _PYTHON_SOURCE + "docstrfmt"),
    "mbake": struct(launcher = "mbake", source = _PYTHON_SOURCE + "mbake"),
    "sqlfluff": struct(launcher = "sqlfluff", source = _PYTHON_SOURCE + "sqlfluff"),
    "yamllint": struct(launcher = "yamllint", source = _PYTHON_SOURCE + "yamllint"),
}

def _python(name, tool):
    """The bundles carry wheels for HOST_PLATFORMS and for PYTHON_VERSION only, so the asset names both; a consumer gets an unavailable stub elsewhere."""
    return _tool(name, tool.source, asset = "dx-" + tool.launcher.replace("_", "-") + "-cp" + PYTHON_VERSION.replace(".", "") + "-{os}-{cpu}.tar.gz", fallbacks = {}, job = "python")

_DOCS_SUBCOMMANDS = {
    "avro_extract": "@rules_dx//tools/docs/avro/extract:avro_extract",
    "beam_extract": "@rules_dx//tools/docs/beam/extract:beam_extract",
    "cc_extract": "@rules_dx//tools/docs/cc/extract:cc_extract",
    "component_extract": "@rules_dx//tools/docs/components/extract:component_extract",
    "d_extract": "@rules_dx//tools/docs/d/extract:d_extract",
    "dart_doc": "@rules_dx//tools/docs/dart/extract:dart_doc",
    "dart_extract": "@rules_dx//tools/docs/dart/extract:dart_extract",
    "dotnet_extract": "@rules_dx//tools/docs/dotnet/extract:dotnet_extract",
    "fortran_extract": "@rules_dx//tools/docs/fortran/extract:fortran_extract",
    "go_extract": "@rules_dx//tools/docs/go/extract:go_extract",
    "haskell_extract": "@rules_dx//tools/docs/haskell/extract:haskell_extract",
    "julia_extract": "@rules_dx//tools/docs/julia/extract:julia_extract",
    "jvm_convert": "@rules_dx//tools/docs/jvm/convert:jvm_convert",
    "lua_extract": "@rules_dx//tools/docs/lua/extract:lua_extract",
    "ocaml_extract": "@rules_dx//tools/docs/ocaml/extract:ocaml_extract",
    "perl_extract": "@rules_dx//tools/docs/perl/extract:perl_extract",
    "php_extract": "@rules_dx//tools/docs/php/extract:php_extract",
    "powershell_extract": "@rules_dx//tools/docs/powershell/extract:powershell_extract",
    "protobuf_extract": "@rules_dx//tools/docs/protobuf/extract:protobuf_extract",
    "python_extract": "@rules_dx//tools/docs/python/extract:python_extract",
    "ruby_extract": "@rules_dx//tools/docs/ruby/extract:ruby_extract",
    "rust_extract": "@rules_dx//tools/docs/rust/extract:rust_extract",
    "schema_extract": "@rules_dx//tools/docs/schema/extract:schema_extract",
    "site_aggregate": "@rules_dx//tools/docs/site/aggregate:site_aggregate",
    "site_build": "@rules_dx//tools/docs/site/build:site_build",
    "site_check": "@rules_dx//tools/docs/site/check:site_check",
    "swift_extract": "@rules_dx//tools/docs/swift/extract:swift_extract",
    "typescript_extract": "@rules_dx//tools/docs/typescript/extract:typescript_extract",
    "zig_extract": "@rules_dx//tools/docs/zig/extract:zig_extract",
}

_LOCK_SUBCOMMANDS = {
    name: "{}:{}".format(package, name)
    for name, package in LOCK_TOOLS.items()
}

DX_SUBCOMMANDS = {
    "android_ops": "@rules_dx//android/private/packaging/ops:android_ops",
    "api_spec_preflight": "@rules_dx//api_spec/private/codegen:api_spec_preflight",
    "appimage_packer": "@rules_dx//appimage/private/tools/packer:appimage_packer",
    "apple_ops": "@rules_dx//apple/private/tools/ops:apple_ops",
    "apple_post_action": "@rules_dx//tools/coverage/collect:apple_post_action_subcommand",
    "archiver": "@rules_dx//deploy/private:archiver",
    "capnpc_rust_dx": "@rules_dx//capnproto/private/tools/capnpc_rust_dx:capnpc_rust_dx_subcommand",
    "capture": "@rules_dx//core/quality/capture:capture",
    "cargo_run": "@rules_dx//rust/private/tools/cargo:cargo_run",
    "cloudflare_verify": "@rules_dx//deploy/private:cloudflare_verify",
    "codegen_shard_writer": "@rules_dx//cli/codegen_shard:codegen_shard_writer",
    "collect_native": "@rules_dx//tools/coverage/collect:collect_native",
    "compile_check": "@rules_dx//cli/compile_check:compile_check",
    "deploy_tool": "@rules_dx//deploy/private:deploy_tool",
    "env_shard_writer": "@rules_dx//core/env/private/tools/env_shard:env_shard_writer",
    "haskell_cabal_paths": "@rules_dx//haskell/private/tools/cabal_paths:haskell_cabal_paths",
    "hasher": "@rules_dx//deploy/private:hasher",
    "lsp_check": "@rules_dx//core/quality/lsp_check:lsp_check",
    "npm_packer": "@rules_dx//deploy/private:npm_packer",
    "oapi_codegen": "@rules_dx//api_spec/private/codegen:oapi_codegen",
    "ocaml_dune": "@rules_dx//cli/ocaml_cc_driver:ocaml_dune",
    "qt_rust_bridge": "@rules_dx//qt/private/tools/rust:qt_rust_bridge_subcommand",
    "quality_parse": "@rules_dx//core/quality/parse:quality_parse",
    "quality_plan": "@rules_dx//core/quality/plan:quality_plan",
    "release_tool": "@rules_dx//deploy/private/release:release_tool_subcommand",
    "release_tree": "@rules_dx//cli/release_tree:release_tree_subcommand",
    "size_checker": "@rules_dx//deploy/private:size_checker",
    "symbols_dsym": "@rules_dx//deploy/private/symbols:symbols_dsym",
    "symbols_pdb": "@rules_dx//deploy/private/symbols:symbols_pdb",
    "symbols_split": "@rules_dx//deploy/private/symbols:symbols_split",
} | _DOCS_SUBCOMMANDS | _LOCK_SUBCOMMANDS

SUBCOMMAND_BINARIES = DX_SUBCOMMANDS | {"starlark_api": "@rules_dx//tools/docs/starlark:starlark_api"}

SUBCOMMAND_TARGETS = ["{}={}".format(name, Label(binary).name) for name, binary in SUBCOMMAND_BINARIES.items()]

SUBCOMMAND_PACKAGES = sorted({"//{}:__pkg__".format(Label(binary).package): None for binary in SUBCOMMAND_BINARIES.values()})

DX_ARGV0_TOOLS = {
    "ghc_musl": "@rules_dx//haskell/private/tools/ghc_musl:ghc_musl_tool",
}

TOOLS = {
    "dx": _tool("dx", "@rules_dx//cli/cli:dx", asset = "dx-{os}-{cpu}"),
    "gazelle": _tool("gazelle", "@dx_gazelle//:gazelle", job = "gazelle"),
    "go": _tool("go", "@rules_dx//go/private/tools/analysis/dx_go:dx_go", job = "go"),
    "launcher": _tool("launcher", "@rules_dx//cli/launcher:exec_launcher", role = "target", fallbacks = {}),
    "runtime": _tool("runtime", "@rules_dx//cli/runtime:dx_runtime", role = "target", fallbacks = {}),
    "capnp": _tool("capnp", "@dx_capnproto//src/capnp:capnp_tool", prebuilt = True),
    "flatc": _tool("flatc", "@dx_flatbuffers//:flatc", prebuilt = True),
    "thrift": _tool("thrift", "@dx_thrift//:thrift_compiler", prebuilt = True),
    "ldoc_main": _tool("ldoc_main", "@rules_dx//tools/docs/lua:ldoc_main", licenses = ["//lua/private:lua_LICENSE.txt", "@dx_luafilesystem//:LICENSE"]),
    "quality_exec": _tool("quality_exec", "@rules_dx//core/quality/exec:quality_exec", notice = True),
    "buf_diff": _tool("buf_diff", "@rules_dx//core/quality/tools/diff:buf_diff", notice = True),
    "quality_schema_check": _tool("quality_schema_check", "@rules_dx//core/quality/schema_check:quality_schema_check", notice = True, licenses = ["@dx_file_schemas//:compose-spec/LICENSE", "@dx_file_schemas//:compose-spec/NOTICE", "@dx_file_schemas//:schemastore/LICENSE", "@dx_file_schemas//:schemastore/NOTICE"]),
    "quality_markdown": _tool("quality_markdown", "@rules_dx//core/quality/markdown:quality_markdown", notice = True),
    "quality_notebook": _tool("quality_notebook", "@rules_dx//core/quality/notebook:quality_notebook", notice = True),
    "quality_xml": _tool("quality_xml", "@rules_dx//core/quality/tools/xml:quality_xml", notice = True),
    "terraform_preflight": _tool("terraform_preflight", "@rules_dx//core/quality/adapter/preflight:terraform_preflight", notice = True),
    "oapi_codegen": _tool("oapi_codegen", "@com_github_oapi_codegen_oapi_codegen_v2//cmd/oapi-codegen", prebuilt = True),
    "gopackagesdriver": _tool("gopackagesdriver", "@rules_go//go/tools/gopackagesdriver", prebuilt = True),
    "msvc_link": _tool("msvc_link", "@rules_dx//rust/private/tools/msvc_paths:msvc_link", platforms = ["windows_arm64", "windows_x86_64"], fallbacks = {}),
    "deadnix": _tool("deadnix", "@rules_dx//rust/private/quality/tools:deadnix_source", platforms = _EXEC_NATIVE_PLATFORMS, prebuilt = True),
    "progenitor": _tool("progenitor", "@rules_dx//rust/private/quality/tools:progenitor_source", platforms = _EXEC_NATIVE_PLATFORMS, prebuilt = True),
    "selene": _tool("selene", "@rules_dx//rust/private/quality/tools:selene_source", platforms = _EXEC_NATIVE_PLATFORMS, prebuilt = True),
    "taplo": _tool("taplo", "@rules_dx//core/quality/tools/taplo:taplo_source", prebuilt = True),
    "topiary": _tool("topiary", "@rules_dx//rust/private/quality/tools:topiary_source", platforms = _EXEC_NATIVE_PLATFORMS, prebuilt = True),
    "avro_union": _jar("avro_union", "@rules_dx//avro/private/tools/avro_union", "dx.avro.tools.AvroUnion"),
    "dokka_extract": _jar("dokka_extract", "@rules_dx//tools/docs/jvm/dokka:dokka_extract", "dx.docs.dokka.DokkaExtract", SHORT_RUN_JVM_FLAGS),
    "javac_check": _jar("javac_check", "@rules_dx//java/private/quality/tools/javac_check", "dx.quality.javac.JavacMain", JVM_CHECK_FLAGS + ERROR_PRONE_JVM_FLAGS),
    "javadoc_extract": _jar("javadoc_extract", "@rules_dx//tools/docs/jvm/javadoc:javadoc_extract", "dx.docs.javadoc.JavadocExtract"),
    "jvm_host": _jar("jvm_host", "@rules_dx//java/private/quality/tools/jvm_host", "dx.quality.host.HostMain", JVM_HOST_FLAGS),
    "jmh_generate": _jar("jmh_generate", "@rules_dx//java/private/jmh:jmh_generate", "dx.bench.JmhGenerate"),
    "maven_projects": _jar("maven_projects", "@rules_dx//java/private/tools/import:maven_projects", "dx.java.maven.MavenProjects"),
    "maven_resolver": _jar("maven_resolver", "@rules_dx//java/private/tools/lock:resolver", "com.github.bazelbuild.rules_jvm_external.resolver.maven.MavenMain", prebuilt = True),
    "pmd_patch": _jar_library("pmd_patch", "@rules_dx//java/private/quality/tools:pmd_patch"),
    "kotlinc_check": _jar("kotlinc_check", "@rules_dx//java/private/quality/tools/kotlinc_check", "dx.quality.kotlinc.KotlincMain", JVM_CHECK_FLAGS),
    "scalac_check": _jar("scalac_check", "@rules_dx//java/private/quality/tools/scalac_check", "dx.quality.scalac.ScalacMain", JVM_CHECK_FLAGS),
    "scaladoc_extract": _jar("scaladoc_extract", "@rules_dx//tools/docs/jvm/scaladoc:scaladoc_extract", "dx.docs.scaladoc.Main", SHORT_RUN_JVM_FLAGS),
    "hpc_lcov": _tool("hpc_lcov", "@rules_dx//haskell/private/coverage:hpc_lcov_source", role = "target", platforms = _HASKELL, job = "haskell"),
    "weeder": _tool("weeder", "@rules_dx//haskell/private/tools/weeder/bin:source", platforms = _HASKELL, prebuilt = True),
    "tree_sitter": _library("tree_sitter", "tree-sitter.dll", "@jvm_tree_sitter//:tree-sitter.dll"),
    "tree_sitter_pkl": _library("tree_sitter_pkl", "tree-sitter-pkl.dll", "@jvm_tree_sitter_pkl//:tree-sitter-pkl.dll"),
    "julia_codegen": _library("julia_codegen", "libjulia-codegen.so", "@rules_dx//julia/private/runtime:libjulia_codegen", ext = ".so", role = "target", platforms = _JULIA),
    "julia_codegen_windows": _library("julia_codegen_windows", "libjulia-codegen.dll", "@rules_dx//julia/private/runtime:libjulia_codegen_windows", role = "target", platforms = ["windows_x86_64"], fallbacks = EMULATED_BY, host = "linux_x86_64"),
    "julia_internal": _library("julia_internal", "libjulia-internal.so", "@rules_dx//julia/private/runtime:libjulia_internal", ext = ".so", role = "target", platforms = _JULIA),
    "julia_internal_windows": _library("julia_internal_windows", "libjulia-internal.dll", "@rules_dx//julia/private/runtime:libjulia_internal_windows", role = "target", platforms = ["windows_x86_64"], fallbacks = EMULATED_BY, host = "linux_x86_64"),
    "pcov": _library("pcov", "pcov.so", "@dx_php_pcov//:pcov.so", ext = ".so", role = "target", platforms = ["linux_arm64", "linux_x86_64", "macos_arm64"]),
    "hlint": _tool("hlint", "@rules_dx//haskell/private/tools/hlint/bin:source", platforms = ["linux_arm64", "macos_arm64"], fallbacks = {}, prebuilt = True),
    "ormolu": _tool("ormolu", "@rules_dx//haskell/private/tools/ormolu/bin:source", platforms = ["linux_arm64"], fallbacks = {}, prebuilt = True),
    "nixfmt": _tool("nixfmt", "@rules_dx//core/quality/tools/nixfmt/bin:nixfmt_source", platforms = ["linux_arm64", "macos_arm64"], fallbacks = {}, prebuilt = True),
    "odoc": _tool("odoc", "@rules_dx//tools/docs/ocaml:odoc_source", platforms = _OCAML, fallbacks = {}, prebuilt = True),
    "zanuda": _tool("zanuda", "@rules_dx//ocaml/private/quality:zanuda_source", platforms = _OCAML, fallbacks = {}, prebuilt = True),
    "ldc2": _tool("ldc2", "@rules_dx//d/private/toolchain:ldc2_source", platforms = _LDC, prebuilt = True),
    "kcov": _tool("kcov", "@rules_dx//tools/coverage/kcov:kcov", role = "target", platforms = ["linux_arm64", "linux_x86_64"], fallbacks = {}, prebuilt = True),
    "aapt2": _tool("aapt2", "@rules_dx//android/private/aosp:aapt2", platforms = ["linux_arm64"], fallbacks = {}, prebuilt = True),
    "zipalign": _tool("zipalign", "@rules_dx//android/private/aosp:zipalign", platforms = ["linux_arm64"], fallbacks = {}, prebuilt = True),
} | {name: _python(name, tool) for name, tool in PYTHON_BUNDLE_TOOLS.items()}

DEV_SOURCE_FALLBACK = {
    "aapt2": "@rules_dx//android/private/aosp:none",
    "kcov": "@rules_dx//tools/coverage/kcov:none",
    "zipalign": "@rules_dx//android/private/aosp:none",
}

NATIVE_TOOLS = sorted([name for name, entry in TOOLS.items() if entry.job != "jars" and name not in PYTHON_BUNDLE_TOOLS and name not in ["dx", "gazelle", "go"]])

JAR_TOOLS = sorted([tool for tool, entry in TOOLS.items() if entry.job == "jars"])

NOTICE_TOOLS = sorted([tool for tool, entry in TOOLS.items() if entry.notice])

PREBUILT_TOOLS = sorted([tool for tool, entry in TOOLS.items() if entry.prebuilt])

def deploy_jar(tool):
    """Returns the deploy jar label of a jar tool, as the release jars job builds it."""
    source = Label(TOOLS[tool].source)
    return "//{}:{}_deploy.jar".format(source.package, source.name)

def split_key(key):
    """Returns (os, cpu) in release spelling for a platform key such as "linux_x86_64"."""
    os, _, cpu = key.partition("_")
    return os, cpu

def release_parts(key):
    """Returns (os, cpu) in the release spelling of the platform key, such as ("windows", "aarch64")."""
    os, _, cpu = PLATFORMS[key]["names"]["release"].partition("_")
    return os, cpu

def asset_name(tool, key):
    """Returns the release asset name of tool on the platform key."""
    os, cpu = split_key(key)
    return TOOLS[tool].asset.format(tool = tool, os = os, cpu = cpu)

def python_hub_lines():
    """Returns one "<name> <launcher>" line per PYTHON_BUNDLE_TOOLS entry, sorted."""
    return sorted([name + " " + tool.launcher for name, tool in PYTHON_BUNDLE_TOOLS.items()])

def library_tools():
    """Returns the sorted names of the jar tools without a main class, which the hub exposes only as `<tool>_deploy.jar`."""
    return [tool for tool in JAR_TOOLS if not TOOLS[tool].main_class]

def target_tools():
    """Returns the sorted names of the tools that run on the target platform."""
    return sorted([tool for tool, entry in TOOLS.items() if entry.role == "target"])

def _runtimes_platforms():
    """The llvm names of the hosts: Linux with the glibc floor, Windows with its MSVC ABI and dynamic or static CRT, each also with musl where the host has it."""
    names = []
    for key in HOST_PLATFORMS:
        row = PLATFORMS[key]
        if row["os"] == "windows":
            names.append(row["names"]["release"] + "_msvc")
            names.append(row["names"]["release"] + "_msvc_static_crt")
            continue
        names.append(row["names"]["release"] + ("_gnu." + GLIBC_FLOOR if row["os"] == "linux" else ""))
        if "musl" in row["libc"]:
            names.append(row["names"]["release"] + "_musl")
    return sorted(names)

ARCHIVES = {
    "dart_analyzer": struct(
        asset = "dx-dart-analyzer-source.tar.gz",
        keyed = True,
        platforms = ["any"],
    ),
    "flang_rt": struct(
        asset = "dx-flang-rt-source.tar.gz",
        keyed = True,
        platforms = ["any"],
    ),
    "ldc_runtime": struct(
        asset = "dx-ldc-runtime-{platform}.tar.gz",
        keyed = True,
        platforms = TOOLS["ldc2"].platforms,
    ),
    "llvm_runtimes": struct(
        asset = "dx-llvm-runtimes-{platform}.tar.zst",
        keyed = True,
        platforms = _runtimes_platforms(),
    ),
    "portable_ruby": struct(
        asset = "dx-portable-ruby-{platform}.tar.gz",
        keyed = True,
        platforms = ["linux_arm64", "linux_x86_64"],
    ),
    "source_files": struct(
        asset = "dx-source-files.tar.gz",
        keyed = False,
        platforms = ["any"],
    ),
}

ANY_HOST = "linux_x86_64"

def archive_host(platform):
    """Returns the platform key an archive for platform builds on: a Mac for the Apple SDK, ANY_HOST otherwise."""
    return "macos_arm64" if platform.startswith("macos_") else ANY_HOST

def tool_host(tool, key):
    """Returns the platform key that builds tool's asset for key: the tool's own host, ANY_HOST for a platform-independent asset, else key itself."""
    return TOOLS[tool].host or (ANY_HOST if key == "any" else key)

def released(platform):
    """Returns whether prebuilts are built and published on the platform key platform."""
    return "unreleased" not in PLATFORMS.get(platform, {})

def prebuilt_registry_lines(tools):
    """Returns one "<tool> <key> <asset> <host>" line per release asset of tools and ARCHIVES that a released host builds, sorted, for the prebuilt release tool."""
    return sorted([
        "{} {} {} {}".format(tool, key, asset_name(tool, key), tool_host(tool, key))
        for tool in tools
        for key in TOOLS[tool].platforms
        if released(tool_host(tool, key))
    ] + [
        "{} {} {} {}".format(name, platform, entry.asset.format(platform = platform), archive_host(platform))
        for name, entry in ARCHIVES.items()
        for platform in entry.platforms
        if released(archive_host(platform))
    ])

def registry_lines(tools = TOOLS):
    """Returns one "<tool> <key> <asset>" line per release asset of tools, sorted, for fill_pins and the prebuilt release tool."""
    return sorted([
        "{} {} {}".format(tool, key, asset_name(tool, key))
        for tool in tools
        for key in TOOLS[tool].platforms
    ])

DX_ARCHIVE = "dx_archive"

def dx_archive_name(key):
    """Returns the name of the release archive that holds dx on the platform key."""
    os, _ = split_key(key)
    return asset_name("dx", key) + (".zip" if os == "windows" else ".tar.gz")

def dx_archive_lines():
    """Returns one "dx_archive <key> <asset>" line per archive of dx, sorted, for fill_pins."""
    return sorted(["{} {} {}".format(DX_ARCHIVE, key, dx_archive_name(key)) for key in TOOLS["dx"].platforms])

_GMP_ASSETS = ["dx-haskell-gmp-LICENSE", "dx-haskell-gmp-ghc-source.tar.xz", "dx-haskell-gmp-source.patch", "dx-haskell-gmp-source.tar.xz"]

def release_lines():
    """Returns one "<job> <kind> <platform> <asset> <label>..." line per file a version release ships.

    The platform is "any" for a file that ships once. The kinds are: dx, the binary a cell archives;
    shim, which holds the hash of that dx; binary, which ships with its own .sha256; notice, the
    licence texts built for one binary; license, the texts of its labels joined; and file, which a
    checksum manifest alone lists.
    """
    lines = []
    for tool, entry in TOOLS.items():
        if entry.prebuilt:
            continue
        label = deploy_jar(tool) if entry.job == "jars" else entry.source.removeprefix("@rules_dx")
        kind = "dx" if tool == "dx" else "binary" if entry.job in ["cell", "gazelle", "go"] else "file"
        for key in entry.platforms:
            asset = asset_name(tool, key)
            lines.append([entry.job, kind, key, asset, label])
            if entry.notice:
                lines.append([entry.job, "notice", key, asset + "-LICENSE", "//deploy/private/release:{}_notice".format(tool)])
        if entry.licenses:
            lines.append([entry.job, "license", "any", "dx-{}-LICENSE".format(tool.replace("_", "-"))] + entry.licenses)
    for key in TOOLS["dx"].platforms:
        os, cpu = split_key(key)
        lines.append(["cell", "shim", key, "dx-shim-{}-{}{}".format(os, cpu, ".exe" if os == "windows" else ""), "//cli/shim:dx_shim_bin"])
    lines += [["haskell", "file", "any", asset] for asset in _GMP_ASSETS]
    return sorted([" ".join(line) for line in lines])
