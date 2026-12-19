"""The language list behind docs/support-matrix.md."""

load("//cc/private/toolchain:pins.bzl", "GCC_VERSION", "LLVM_CLANG_VERSION")
load("//core/modules:langs.bzl", "LANGS")
load("//core/modules:lock_registry.bzl", "LOCK_REGISTRY")
load("//core/modules:platforms.bzl", "SUPPORTED_PLATFORMS", TABLE = "PLATFORMS")
load("//core/private/pins:dx_doxygen.bzl", "DATA")
load("//tools/docs/cc:repos.bzl", DOXYGEN_UNSUPPORTED_REASON = "UNSUPPORTED_REASON")
load("//tools/platforms:defs.bzl", "WINDOWS_MSVC_HOST_CONSTRAINTS")

def _display_order(name):
    return (TABLE[name]["os"], 0 if TABLE[name]["cpu"] == "x86_64" else 1)

PLATFORMS = [
    {
        "constraints": WINDOWS_MSVC_HOST_CONSTRAINTS if TABLE[name]["os"] == "windows" else [],
        "cpu": TABLE[name]["cpu"],
        "id": name,
        "os": TABLE[name]["os"],
    }
    for name in sorted(SUPPORTED_PLATFORMS, key = _display_order)
]

SECTIONS = ["languages", "targets", "compilers", "formats"]

API_COMPAT_TOOLS = {
    "conan_deploy": "not available",
    "cpan_deploy": "not available",
    "crates_deploy": "cargo-semver-checks",
    "github_deploy": "apidiff",
    "hackage_deploy": "not available",
    "hex_deploy": "not available",
    "luarocks_deploy": "not available",
    "maven_deploy": "japicmp",
    "npm_deploy": "api-extractor",
    "nuget_deploy": "Microsoft.DotNet.ApiCompat",
    "pub_deploy": "dart_apitool",
    "pypi_deploy": "griffe",
    "rubygems_deploy": "not available",
}

ROWS = [
    {"name": "astro", "section": "languages", "title": LANGS["astro"]["title"]},
    {
        "name": "cc",
        "section": "languages",
        "title": LANGS["cc"]["title"],
    },
    {
        "compiler": "gcc",
        "families": [],
        "name": "cc_gcc",
        "section": "compilers",
        "title": "GCC " + GCC_VERSION + " (`gcc`)",
    },
    {
        "compiler": "llvm",
        "families": [],
        "name": "cc_llvm",
        "section": "compilers",
        "title": "LLVM " + LLVM_CLANG_VERSION + " (`llvm`, default)",
    },
    {
        "compiler": "msvc",
        "families": [],
        "name": "cc_msvc",
        "section": "compilers",
        "title": "Microsoft cl.exe (`msvc`)",
    },
    {"name": "csharp", "section": "languages", "title": LANGS["csharp"]["title"]},
    {
        "name": "cuda",
        "section": "languages",
        "title": LANGS["cuda"]["title"],
    },
    {"name": "d", "section": "languages", "title": LANGS["d"]["title"]},
    {"name": "dart", "section": "languages", "title": LANGS["dart"]["title"]},
    {
        "name": "elixir",
        "section": "languages",
        "title": LANGS["elixir"]["title"],
    },
    {
        "name": "erlang",
        "section": "languages",
        "title": LANGS["erlang"]["title"],
    },
    {
        "families": ["dart"],
        "name": "flutter",
        "section": "languages",
        "title": LANGS["flutter"]["title"],
    },
    {"name": "fortran", "section": "languages", "title": LANGS["fortran"]["title"]},
    {"name": "fsharp", "section": "languages", "title": LANGS["fsharp"]["title"]},
    {"name": "go", "section": "languages", "title": LANGS["go"]["title"]},
    {"name": "haskell", "section": "languages", "title": LANGS["haskell"]["title"]},
    {"name": "java", "section": "languages", "title": LANGS["java"]["title"]},
    {"name": "javascript", "section": "languages", "title": LANGS["javascript"]["title"]},
    {"name": "julia", "section": "languages", "title": LANGS["julia"]["title"]},
    {"name": "kotlin", "section": "languages", "title": LANGS["kotlin"]["title"]},
    {"name": "lua", "section": "languages", "title": LANGS["lua"]["title"]},
    {"name": "mdx", "section": "languages", "title": LANGS["mdx"]["title"]},
    {"name": "ocaml", "section": "languages", "title": LANGS["ocaml"]["title"]},
    {"name": "perl", "section": "languages", "title": LANGS["perl"]["title"]},
    {"name": "php", "section": "languages", "title": LANGS["php"]["title"]},
    {"name": "powershell", "section": "languages", "title": LANGS["powershell"]["title"]},
    {"name": "protobuf", "section": "languages", "title": "Protobuf"},
    {
        "name": "python",
        "section": "languages",
        "title": LANGS["python"]["title"],
    },
    {"name": "ruby", "section": "languages", "title": LANGS["ruby"]["title"]},
    {
        "name": "rust",
        "section": "languages",
        "title": LANGS["rust"]["title"],
    },
    {"name": "scala", "section": "languages", "title": LANGS["scala"]["title"]},
    {"name": "svelte", "section": "languages", "title": LANGS["svelte"]["title"]},
    {"name": "swift", "section": "languages", "title": LANGS["swift"]["title"]},
    {"name": "typescript", "section": "languages", "title": LANGS["typescript"]["title"]},
    {"name": "vue", "section": "languages", "title": LANGS["vue"]["title"]},
    {"name": "zig", "section": "languages", "title": LANGS["zig"]["title"]},
    {
        "families": [],
        "name": "android",
        "section": "targets",
        "title": "Android",
    },
    {
        "families": [],
        "name": "appimage",
        "section": "targets",
        "title": "AppImage",
    },
    {
        "families": ["objc"],
        "name": "apple",
        "section": "targets",
        "title": "Apple",
        "workflows": ["evidence.yml"],
    },
    {
        "families": ["dockerfile"],
        "name": "dockerfile",
        "section": "targets",
        "title": "Dockerfile",
    },
    {
        "families": ["make"],
        "name": "make",
        "section": "targets",
        "title": "Make",
    },
    {
        "families": ["cmake"],
        "name": "cmake",
        "section": "targets",
        "title": "CMake",
    },
    {"families": [], "name": "msix", "section": "targets", "title": "MSIX"},
    {
        "families": ["qml"],
        "name": "qt",
        "section": "targets",
        "title": "Qt",
    },
    {"families": [], "name": "wasi", "section": "targets", "title": "WASI"},
    {"name": "css", "section": "formats", "title": "CSS"},
    {"name": "graphql", "section": "formats", "title": "GraphQL"},
    {"name": "markdown", "section": "formats", "title": "Markdown"},
    {"name": "shell", "section": "formats", "title": "Shell"},
    {"name": "starlark", "section": "formats", "title": "Starlark"},
    {"name": "toml", "section": "formats", "title": "TOML"},
    {"name": "api_spec", "section": "formats", "title": "API specs"},
    {"name": "ansible", "section": "formats", "title": "Ansible"},
    {"families": ["avro"], "name": "avro", "section": "languages", "title": LANGS["avro"]["title"]},
    {"families": ["capnp"], "name": "capnproto", "section": "formats", "title": "Cap'n Proto"},
    {"name": "bicep", "section": "formats", "title": "Bicep"},
    {"name": "cloudformation", "section": "formats", "title": "CloudFormation"},
    {"name": "flatbuffers", "section": "formats", "title": "FlatBuffers"},
    {"name": "jupyter", "section": "formats", "title": "Jupyter"},
    {"name": "helm", "section": "formats", "title": "Helm"},
    {"name": "kubernetes", "section": "formats", "title": "Kubernetes"},
    {"name": "nix", "section": "formats", "title": "Nix"},
    {"families": ["oci_image"], "name": "oci", "section": "formats", "title": "OCI images"},
    {"name": "rego", "section": "formats", "title": "Rego"},
    {"name": "cue", "section": "formats", "title": "CUE"},
    {"name": "gherkin", "section": "formats", "title": "Gherkin"},
    {"families": ["core"], "name": "github_workflow", "section": "formats", "title": "GitHub workflows"},
    {"name": "html_template", "section": "formats", "title": "HTML templates"},
    {"name": "jsonnet", "section": "formats", "title": "Jsonnet"},
    {"name": "latex", "section": "formats", "title": "LaTeX"},
    {"name": "pkl", "section": "formats", "title": "Pkl"},
    {"name": "rst", "section": "formats", "title": "reStructuredText"},
    {"name": "asciidoc", "section": "formats", "title": "AsciiDoc"},
    {"name": "sql", "section": "formats", "title": "SQL"},
    {"name": "terraform", "section": "formats", "title": "Terraform"},
    {"name": "thrift", "section": "formats", "title": "Thrift"},
    {"name": "typst", "section": "formats", "title": "Typst"},
    {"name": "xml", "section": "formats", "title": "XML"},
    {"name": "yaml", "section": "formats", "title": "YAML"},
]

NO_DOC = struct(tool = "", shard = "")

_DOXYGEN_NOT_APPLICABLE = {
    platform["id"]: DOXYGEN_UNSUPPORTED_REASON
    for platform in PLATFORMS
    if platform["id"] not in DATA["cells"]
}

def unmanaged_deps(unmanaged, deps, unmanaged_reason):
    """Appends the lock files dx has no dependency set for to a deps cell.

    Args:
        unmanaged: the unmanaged_lockfiles of a lang.json.
        deps: the dependency sets the cell already names, or None.
        unmanaged_reason: why those lock files have no set, or None.

    Returns:
        The deps cell text.
    """
    if not unmanaged:
        return deps
    none = "none for " + " and ".join(["`" + lock + "`" for lock in unmanaged])
    if unmanaged_reason:
        none += ": " + unmanaged_reason
    return deps + "; " + none if deps else none

def _language(name, bench = None, fuzz = None, deps = None, unmanaged_reason = None, doc = None, dead_code = None, not_applicable = None):
    deps = unmanaged_deps(LANGS.get(name, {}).get("unmanaged_lockfiles"), deps, unmanaged_reason)
    return struct(
        name = name,
        bench = bench,
        fuzz = fuzz,
        deps = deps,
        doc = doc,
        dead_code = dead_code,
        not_applicable = not_applicable,
    )

LANGUAGES = [
    _language(
        "android",
    ),
    _language(
        "appimage",
        not_applicable = {
            "macos_arm64": "AppImage is a Linux format",
            "windows_x86_64": "AppImage is a Linux format",
            "windows_arm64": "AppImage is a Linux format",
        },
    ),
    _language(
        "apple",
    ),
    _language(
        "astro",
        deps = "`npm`",
        doc = struct(tool = "astro-compiler", shard = "astro_doc_shard"),
        dead_code = ["eslint @typescript-eslint/no-unused-vars"],
    ),
    _language(
        "avro",
        deps = "none: schemas only, no packages",
        doc = struct(tool = "avro-tools", shard = "avro_doc_shard"),
        dead_code = ["none"],
    ),
    _language(
        "cc",
        bench = "cc_bench",
        fuzz = "cc_fuzz_test",
        unmanaged_reason = "there is no vcpkg set",
        doc = struct(tool = "doxygen", shard = "cc_doc_shard", not_applicable = _DOXYGEN_NOT_APPLICABLE),
        dead_code = ["clang_tidy misc-unused-parameters, misc-unused-using-decls"],
    ),
    _language(
        "cc_gcc",
        not_applicable = {
            "macos_arm64": "The GCC backend builds only for Linux",
            "windows_arm64": "The GCC backend builds only for Linux",
            "windows_x86_64": "The GCC backend builds only for Linux",
        },
    ),
    _language(
        "cc_msvc",
        not_applicable = {
            "linux_arm64": "Microsoft cl.exe runs only on Windows",
            "linux_x86_64": "Microsoft cl.exe runs only on Windows",
            "macos_arm64": "Microsoft cl.exe runs only on Windows",
        },
    ),
    _language(
        "csharp",
        bench = "csharp_bench",
        fuzz = "csharp_fuzz_test",
        deps = "`nuget`",
        doc = struct(tool = "csharp doc driver", shard = "csharp_doc_shard"),
        dead_code = ["roslyn IDE0051, IDE0052, IDE0060, IDE0005"],
    ),
    _language(
        "cuda",
        deps = "none: the CUDA toolkit is a pinned download",
        doc = struct(tool = "doxygen", shard = "cuda_doc_shard", not_applicable = _DOXYGEN_NOT_APPLICABLE),
        dead_code = ["none"],
    ),
    _language(
        "d",
        bench = "d_bench",
        fuzz = "d_fuzz_test",
        deps = "`dub` (no advisories)",
        doc = struct(tool = "ldc ddoc", shard = "d_doc_shard"),
        dead_code = ["none"],
    ),
    _language(
        "dart",
        bench = "dart_bench",
        deps = "`pub`",
        doc = struct(tool = "dart doc", shard = "dart_doc_shard"),
        dead_code = ["dart unused_element"],
    ),
    _language(
        "elixir",
        bench = "elixir_bench",
        deps = "`hex`",
        doc = struct(tool = "Code.fetch_docs", shard = "elixir_doc_shard"),
        dead_code = ["elixirc unused variable, unused function"],
    ),
    _language(
        "erlang",
        bench = "erlang_bench",
        deps = "`hex` from `" + LOCK_REGISTRY["hex"]["lock"] + "` or an `erlang.rebar` `rebar.lock`",
        doc = struct(tool = "edoc", shard = "erlang_doc_shard"),
        dead_code = ["erlc warn_unused_vars, warn_unused_function"],
    ),
    _language(
        "flutter",
        deps = "`pub`",
        doc = struct(tool = "dart doc", shard = "dart_doc_shard"),
        dead_code = ["dart unused_element"],
    ),
    _language(
        "fortran",
        deps = "the `fpm.lock` tag of the `fpm` extension builds the locked packages; `dx security` and `dx license` read it, `dx update` runs the fpm lock step",
        doc = struct(tool = "ford", shard = "fortran_doc_shard"),
        dead_code = ["fortitude C191 unreachable-statement"],
    ),
    _language(
        "fsharp",
        bench = "fsharp_bench",
        fuzz = "fsharp_fuzz_test",
        deps = "`nuget`",
        doc = struct(tool = "fsharp doc driver", shard = "fsharp_doc_shard"),
        dead_code = ["fsc FS1182 (--warnon:1182)"],
    ),
    _language(
        "go",
        bench = "go_bench",
        fuzz = "go_fuzz_test",
        deps = "`go`; cgo is not supported on `windows_x86_64` and `windows_arm64`: the hermetic Windows toolchain is MSVC ABI only, and cgo needs the MinGW (GNU) ABI",
        doc = struct(tool = "go doc", shard = "go_doc_shard"),
        dead_code = ["staticcheck U1000"],
    ),
    _language(
        "haskell",
        bench = "haskell_bench",
        deps = "`hackage` from `" + LOCK_REGISTRY["cabal"]["state"] + "`",
        doc = struct(tool = "haddock", shard = "haskell_doc_shard"),
        dead_code = ["ghc -Wunused-local-binds, -Wunused-matches (-Wall)"],
    ),
    _language(
        "java",
        bench = "java_bench",
        fuzz = "java_fuzz_test",
        deps = "`maven`",
        doc = struct(tool = "javadoc", shard = "java_doc_shard"),
        dead_code = ["pmd UnusedLocalVariable, UnusedPrivateField, UnusedPrivateMethod, UnusedFormalParameter"],
    ),
    _language(
        "javascript",
        bench = "javascript_bench",
        fuzz = "javascript_fuzz_test",
        deps = "`npm`",
        doc = struct(tool = "typedoc", shard = "javascript_doc_shard"),
        dead_code = ["eslint no-unused-vars"],
    ),
    _language(
        "julia",
        bench = "julia_bench",
        deps = "`julia`",
        doc = struct(tool = "documenter", shard = "julia_doc_shard"),
        dead_code = ["none"],
    ),
    _language(
        "kotlin",
        bench = "kotlin_bench",
        fuzz = "kotlin_fuzz_test",
        deps = "`maven`",
        doc = struct(tool = "dokka", shard = "kotlin_doc_shard"),
        dead_code = ["detekt"],
    ),
    _language(
        "lua",
        bench = "lua_bench",
        deps = "`luarocks` (no advisories)",
        doc = struct(tool = "ldoc", shard = "lua_doc_shard"),
        dead_code = ["selene unused_variable"],
    ),
    _language(
        "mdx",
        deps = "`npm`",
        doc = struct(tool = "mdx", shard = "mdx_doc_shard"),
        dead_code = ["eslint no-unused-vars"],
    ),
    _language(
        "msix",
    ),
    _language(
        "nix",
        dead_code = ["deadnix"],
    ),
    _language(
        "ocaml",
        bench = "ocaml_bench",
        fuzz = "ocaml_fuzz_test",
        deps = "`opam`",
        doc = struct(tool = "odoc", shard = "ocaml_doc_shard"),
        dead_code = ["ocamlc warnings 26, 27, 32 to 39"],
    ),
    _language(
        "perl",
        bench = "perl_bench",
        deps = "`cpan`",
        doc = struct(tool = "pod (perl)", shard = "perl_doc_shard"),
        dead_code = ["perlcritic ProhibitUnusedVariables"],
    ),
    _language(
        "php",
        bench = "php_bench",
        deps = "`packagist`",
        doc = struct(tool = "phpdocumentor", shard = "php_doc_shard"),
        dead_code = ["phpcs Generic.CodeAnalysis.UnusedFunctionParameter"],
    ),
    _language(
        "powershell",
        deps = "`powershell` (no advisories)",
        doc = struct(tool = "pwsh", shard = "powershell_doc_shard"),
        dead_code = ["psscriptanalyzer PSUseDeclaredVarsMoreThanAssignments"],
    ),
    _language(
        "protobuf",
        deps = "none: schemas only, no packages",
        doc = struct(tool = "protoc", shard = "api_spec_protobuf_doc_shard"),
        dead_code = ["none"],
    ),
    _language(
        "python",
        bench = "python_bench",
        fuzz = "python_fuzz_test",
        deps = "`uv`",
        unmanaged_reason = "uv is the supported manager",
        doc = struct(tool = "griffe", shard = "python_doc_shard"),
        dead_code = ["ruff F401, F841"],
    ),
    _language(
        "qt",
    ),
    _language(
        "ruby",
        bench = "ruby_bench",
        deps = "`ruby`",
        doc = struct(tool = "yard", shard = "ruby_doc_shard"),
        dead_code = ["rubocop Lint/UselessAssignment"],
    ),
    _language(
        "rust",
        bench = "rust_bench",
        fuzz = "rust_fuzz_test",
        deps = "`cargo`",
        doc = struct(tool = "rustdoc", shard = "rust_docs_site"),
        dead_code = ["rustc dead_code"],
    ),
    _language(
        "scala",
        bench = "scala_bench",
        fuzz = "scala_fuzz_test",
        deps = "`maven`",
        doc = struct(tool = "scaladoc", shard = "scala_doc_shard"),
        dead_code = ["scalac -Wunused"],
    ),
    _language(
        "shell",
        dead_code = ["shellcheck SC2034"],
    ),
    _language(
        "starlark",
        dead_code = ["buildifier unused-variable"],
    ),
    _language(
        "svelte",
        deps = "`npm`",
        doc = struct(tool = "svelte2tsx", shard = "svelte_doc_shard"),
        dead_code = ["eslint @typescript-eslint/no-unused-vars"],
    ),
    _language(
        "swift",
        bench = "swift_bench",
        fuzz = "swift_fuzz_test",
        deps = "`swiftpm`",
        doc = struct(tool = "swift-symbolgraph-extract", shard = "swift_doc_shard"),
    ),
    _language(
        "typescript",
        bench = "typescript_bench",
        fuzz = "typescript_fuzz_test",
        deps = "`npm`",
        doc = struct(tool = "typedoc", shard = "typescript_doc_shard"),
        dead_code = ["eslint no-unused-vars"],
    ),
    _language(
        "vue",
        deps = "`npm`",
        doc = struct(tool = "vue-component-meta", shard = "vue_doc_shard"),
        dead_code = ["eslint @typescript-eslint/no-unused-vars"],
    ),
    _language(
        "wasi",
    ),
    _language(
        "zig",
        bench = "zig_bench",
        deps = "`zig_deps` (`" + LOCK_REGISTRY["zig"]["manifest"] + "` `.dependencies`, pinned by sha256)",
        doc = struct(tool = "zig std.zig.Ast", shard = "zig_doc_shard"),
        dead_code = ["zig ast-check unused local, unused parameter"],
    ),
]

def _view(field):
    return {lang.name: getattr(lang, field) for lang in LANGUAGES if getattr(lang, field) != None}

BENCH = _view("bench")
FUZZ = _view("fuzz")
DEPENDENCIES = _view("deps")
DEAD_CODE = _view("dead_code")
PLATFORM_NOT_APPLICABLE = _view("not_applicable") | {name: LANGS[name]["unsupported"] for name in LANGS if "unsupported" in LANGS[name]}
DOC_TOOLS = {
    lang.name: (None if lang.doc == NO_DOC else {"tool": lang.doc.tool, "shard": lang.doc.shard, "not_applicable": getattr(lang.doc, "not_applicable", {})})
    for lang in LANGUAGES
    if lang.doc != None
}

NOT_LANGUAGES = [
    "api",
    "containers",
    "e2e",
    "ci",
    "cli",
    "config",
    "containers",
    "core",
    "deploy",
    "docs",
    "dotnet",
    "dx",
    "examples",
    "families",
    "gazelle",
    "patches",
    "platforms",
    "third_party",
    "tools",
]

COMPILER_BLOCKERS = {}

COMPILER_PROBES = {"gcc": "//cc/tests:identity_gcc", "llvm": "//cc/tests:identity", "msvc": "//cc/tests:identity_msvc"}

COMPILER_PLATFORM_PROBES = {
    "gcc": {"linux_arm64": "//cc/tests:identity_gcc_arm64_native"},
    "msvc": {"windows_arm64": "//cc/tests:identity_msvc_arm64_native"},
}

def support_matrix_inputs():
    """Returns the workflow files the reader opens."""
    return sorted({"//.github:workflows/" + workflow: True for row in ROWS for workflow in row.get("workflows", [])}.keys())
