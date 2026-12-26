"""The language list behind docs/support-matrix.md."""

load("@dx_langs//:langs.bzl", "LANGS", "NON_LANGUAGES")
load("//cc/private/toolchain:pins.bzl", "GCC_VERSION", "LLVM_CLANG_VERSION")
load("//core:platform.bzl", "PLATFORM_LABELS")
load("//core/modules:lock_registry.bzl", "LOCK_REGISTRY")
load("//core/modules:platforms.bzl", TABLE = "PLATFORMS")
load("//core/platforms:limits.bzl", "LIMITS")
load("//core/quality:support.bzl", "SUPPORT_PLATFORMS")
load("//tools/platforms:defs.bzl", "WINDOWS_MSVC_HOST_CONSTRAINTS")

visibility("private")

PLATFORMS = [
    {
        "constraints": WINDOWS_MSVC_HOST_CONSTRAINTS if TABLE[name]["os"] == "windows" else [],
        "cpu": TABLE[name]["cpu"],
        "id": name,
        "os": TABLE[name]["os"],
    }
    for name in SUPPORT_PLATFORMS
]

UNSUPPORTED_HOSTS = {name: row["unsupported"] for name, row in TABLE.items() if "unsupported" in row}

TARGET_PLATFORMS = {name: TABLE[name]["owner"] for name in PLATFORM_LABELS if not TABLE[name]["host"]}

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
    {"name": "protobuf", "section": "languages", "title": LANGS["protobuf"]["title"]},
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

def unmanaged_deps(unmanaged, deps, unmanaged_reason):
    """Returns the deps cell text with the lock files dx has no dependency set for, and why when a reason is given."""
    if not unmanaged:
        return deps
    none = "none for " + " and ".join(["`" + lock + "`" for lock in unmanaged])
    if unmanaged_reason:
        none += ": " + unmanaged_reason
    return deps + "; " + none if deps else none

def gap(reason, ours = None):
    """Returns the entry of a column with no value, which shows the reason and, for work of our own, its issue."""
    return struct(reason = reason, ours = ours)

def _unbuilt(tool):
    return gap("no rule for {} yet".format(tool), ours = 20640)

def _language(name, bench = None, fuzz = None, deps = None, unmanaged_reason = None, doc = None, dead_code = None):
    deps = unmanaged_deps(LANGS.get(name, {}).get("unmanaged_lockfiles"), deps, unmanaged_reason)
    return struct(
        name = name,
        bench = bench,
        fuzz = fuzz,
        deps = deps,
        doc = doc,
        dead_code = dead_code,
    )

LANGUAGES = [
    _language(
        "android",
    ),
    _language(
        "ansible",
        dead_code = gap("`ansible_lint` has no rule for an unused variable"),
    ),
    _language(
        "api_spec",
        dead_code = {"redocly": ["no-unused-components"]},
    ),
    _language(
        "appimage",
    ),
    _language(
        "apple",
        dead_code = {"clang_tidy": ["clang-analyzer-osx.cocoa.UnusedIvars", "misc-unused-parameters"]},
    ),
    _language(
        "asciidoc",
        dead_code = gap("prose; it declares no code"),
    ),
    _language(
        "astro",
        bench = gap("a component is not a program; use `typescript_bench` for the code it imports"),
        fuzz = gap("a component is not a program; use `typescript_fuzz_test` for the code it imports"),
        deps = "`npm`",
        doc = struct(tool = "astro-compiler", shard = "astro_doc_shard"),
        dead_code = {"eslint": ["@typescript-eslint/no-unused-vars"]},
    ),
    _language(
        "avro",
        bench = gap("schemas have no code to run"),
        fuzz = gap("schemas have no code to run"),
        deps = "none: schemas only, no packages",
        doc = struct(tool = "avro-tools", shard = "avro_doc_shard"),
        dead_code = gap("schemas only; `avro_tools` has no rule for an unused type"),
    ),
    _language(
        "bicep",
        dead_code = {"bicep": ["no-unused-params", "no-unused-vars", "no-unused-imports", "no-unused-types", "no-unused-existing-resources"]},
    ),
    _language(
        "capnproto",
        dead_code = gap("schemas only; `capnp` has no rule for an unused type"),
    ),
    _language(
        "cc",
        bench = "cc_bench",
        fuzz = "cc_fuzz_test",
        deps = "none: there is no set for `vcpkg`; dx names the file as not checked",
        doc = struct(tool = "doxygen", shard = "cc_doc_shard", not_applicable = LIMITS["cc_doxygen"]["unsupported"]),
        dead_code = {"clang_tidy": ["misc-unused-parameters", "misc-unused-using-decls"]},
    ),
    _language(
        "cloudformation",
        dead_code = {"cfn_lint": ["W2001", "W7001", "W8001"]},
    ),
    _language(
        "cmake",
        dead_code = gap("`cmakelint` has no rule for unused code"),
    ),
    _language(
        "csharp",
        bench = "csharp_bench",
        fuzz = "csharp_fuzz_test",
        deps = "`nuget`",
        doc = struct(tool = "csharp doc driver", shard = "csharp_doc_shard"),
        dead_code = {"roslyn": ["IDE0051", "IDE0052", "IDE0060", "IDE0005"]},
    ),
    _language(
        "css",
        dead_code = gap("`stylelint` has no rule for an unused selector, which only the pages can show"),
    ),
    _language(
        "cuda",
        bench = _unbuilt("nvbench"),
        fuzz = _unbuilt("cuFuzz"),
        deps = "none: the CUDA toolkit is a pinned download",
        doc = struct(tool = "doxygen", shard = "cuda_doc_shard", not_applicable = LIMITS["cc_doxygen"]["unsupported"]),
        dead_code = {"clang_tidy": ["misc-unused-parameters", "misc-unused-using-decls"]},
    ),
    _language(
        "cue",
        dead_code = {"cue": ["imported and not used"]},
    ),
    _language(
        "d",
        bench = "d_bench",
        fuzz = "d_fuzz_test",
        deps = "`dub` (no advisories)",
        doc = struct(tool = "ldc ddoc", shard = "d_doc_shard"),
        dead_code = {"dscanner": ["unused_variable_check", "unused_parameter_check", "unused_label_check"]},
    ),
    _language(
        "dart",
        bench = "dart_bench",
        fuzz = _unbuilt("fuzz.dart"),
        deps = "`pub`",
        doc = struct(tool = "dart doc", shard = "dart_doc_shard"),
        dead_code = {"dart": ["unused_element"]},
    ),
    _language(
        "dockerfile",
        dead_code = {"hadolint": ["SC2034"]},
    ),
    _language(
        "elixir",
        bench = "elixir_bench",
        fuzz = _unbuilt("ExFuzz"),
        deps = "`hex`",
        doc = struct(tool = "Code.fetch_docs", shard = "elixir_doc_shard"),
        dead_code = {"elixirc": ["unused variable", "unused function"]},
    ),
    _language(
        "erlang",
        bench = "erlang_bench",
        fuzz = _unbuilt("ExFuzz"),
        deps = "`hex` from `" + LOCK_REGISTRY["hex"]["lock"] + "` or an `erlang.rebar` `rebar.lock`",
        doc = struct(tool = "edoc", shard = "erlang_doc_shard"),
        dead_code = {"erlc": ["warn_unused_vars", "warn_unused_function"]},
    ),
    _language(
        "flatbuffers",
        dead_code = gap("schemas only; `flatc` has no rule for an unused type"),
    ),
    _language(
        "flutter",
        bench = _unbuilt("benchmarkWidgets"),
        fuzz = _unbuilt("fuzz.dart"),
        deps = "`pub`",
        doc = struct(tool = "dart doc", shard = "dart_doc_shard"),
        dead_code = {"dart": ["unused_element"]},
    ),
    _language(
        "fortran",
        bench = _unbuilt("benchmark.f"),
        fuzz = _unbuilt("libFuzzer"),
        deps = "the `fpm.lock` tag of the `fpm` extension builds the locked packages; `dx security` and `dx license` read it, `dx update` runs the fpm lock step",
        doc = struct(tool = "ford", shard = "fortran_doc_shard"),
        dead_code = {"fortitude": ["C191 unreachable-statement"]},
    ),
    _language(
        "fsharp",
        bench = "fsharp_bench",
        fuzz = "fsharp_fuzz_test",
        deps = "`nuget`",
        doc = struct(tool = "fsharp doc driver", shard = "fsharp_doc_shard"),
        dead_code = {"fsc": ["FS1182"]},
    ),
    _language(
        "gherkin",
        dead_code = {"gplint": ["no-unused-variables"]},
    ),
    _language(
        "github_workflow",
        dead_code = gap("`actionlint` and `zizmor` have no rule for unused code"),
    ),
    _language(
        "go",
        bench = "go_bench",
        fuzz = "go_fuzz_test",
        deps = "`go`",
        doc = struct(tool = "go doc", shard = "go_doc_shard"),
        dead_code = {"staticcheck": ["U1000"]},
    ),
    _language(
        "graphql",
        dead_code = {"graphql_eslint": ["no-unreachable-types", "no-unused-fragments", "no-unused-variables"]},
    ),
    _language(
        "haskell",
        bench = "haskell_bench",
        fuzz = gap("Haskell has no maintained coverage-guided fuzzer"),
        deps = "`hackage` from `" + LOCK_REGISTRY["cabal"]["state"] + "`",
        doc = struct(tool = "haddock", shard = "haskell_doc_shard"),
        dead_code = {"ghc": ["-Wunused-local-binds", "-Wunused-matches"], "weeder": ["unused top-level definition"]},
    ),
    _language(
        "helm",
        dead_code = gap("`helm` has no rule for an unused value"),
    ),
    _language(
        "html_template",
        dead_code = gap("`djlint` has no rule for unused code"),
    ),
    _language(
        "java",
        bench = "java_bench",
        fuzz = "java_fuzz_test",
        deps = "`maven`",
        unmanaged_reason = "`maven_install.json` is the supported lock file",
        doc = struct(tool = "javadoc", shard = "java_doc_shard"),
        dead_code = {"pmd": ["UnusedLocalVariable", "UnusedPrivateField", "UnusedPrivateMethod", "UnusedFormalParameter"]},
    ),
    _language(
        "javascript",
        bench = "javascript_bench",
        fuzz = "javascript_fuzz_test",
        deps = "`npm`",
        unmanaged_reason = "pnpm is the supported manager",
        doc = struct(tool = "typedoc", shard = "javascript_doc_shard"),
        dead_code = {"eslint": ["no-unused-vars"]},
    ),
    _language(
        "julia",
        bench = "julia_bench",
        fuzz = _unbuilt("Fuzz.jl"),
        deps = "`julia`",
        doc = struct(tool = "documenter", shard = "julia_doc_shard"),
        dead_code = {"julialint": ["unused_binding", "unused_function_argument", "unused_type_parameter"]},
    ),
    _language(
        "jsonnet",
        dead_code = {"jsonnet_lint": ["Unused variable"]},
    ),
    _language(
        "jupyter",
        dead_code = {"ruff": ["F401", "F841"]},
    ),
    _language(
        "kotlin",
        bench = "kotlin_bench",
        fuzz = "kotlin_fuzz_test",
        deps = "`maven`",
        doc = struct(tool = "dokka", shard = "kotlin_doc_shard"),
        dead_code = {"detekt": ["UnusedImports", "UnusedParameter", "UnusedPrivateClass", "UnusedPrivateMember", "UnusedPrivateProperty"]},
    ),
    _language(
        "kubernetes",
        dead_code = gap("manifests only; the cluster reads every object"),
    ),
    _language(
        "latex",
        dead_code = gap("`chktex` has no rule for an unused macro"),
    ),
    _language(
        "lua",
        bench = "lua_bench",
        fuzz = _unbuilt("luzer"),
        deps = "`luarocks` (no advisories)",
        doc = struct(tool = "ldoc", shard = "lua_doc_shard"),
        dead_code = {"selene": ["unused_variable"]},
    ),
    _language(
        "make",
        dead_code = gap("`checkmake` has no rule for an unused target or variable"),
    ),
    _language(
        "markdown",
        dead_code = gap("prose; it declares no code"),
    ),
    _language(
        "mdx",
        bench = gap("a page is not a program; use `javascript_bench` for the code it imports"),
        fuzz = gap("a page is not a program; use `javascript_fuzz_test` for the code it imports"),
        deps = "`npm`",
        doc = struct(tool = "mdx", shard = "mdx_doc_shard"),
        dead_code = {"eslint": ["no-unused-vars"]},
    ),
    _language(
        "msix",
    ),
    _language(
        "nix",
        dead_code = {"deadnix": ["unused_let_binding"]},
    ),
    _language(
        "ocaml",
        bench = "ocaml_bench",
        fuzz = "ocaml_fuzz_test",
        deps = "`opam`",
        doc = struct(tool = "odoc", shard = "ocaml_doc_shard"),
        dead_code = {"ocaml": ["warnings 26, 27, 32 to 39"]},
    ),
    _language(
        "oci",
        dead_code = gap("an image config; it declares no code"),
    ),
    _language(
        "perl",
        bench = "perl_bench",
        fuzz = gap("Perl has no maintained coverage-guided fuzzer"),
        deps = "`cpan`",
        doc = struct(tool = "pod (perl)", shard = "perl_doc_shard"),
        dead_code = {"perlcritic": ["ProhibitUnusedVariables"]},
    ),
    _language(
        "php",
        bench = "php_bench",
        fuzz = _unbuilt("PHP-Fuzzer"),
        deps = "`packagist`",
        doc = struct(tool = "phpdocumentor", shard = "php_doc_shard"),
        dead_code = {"phpcs": ["Generic.CodeAnalysis.UnusedFunctionParameter"]},
    ),
    _language(
        "pkl",
        dead_code = {"pkl_lsp": ["Unused property", "Unused parameter", "Unused variable"]},
    ),
    _language(
        "powershell",
        bench = _unbuilt("BenchmarkDotNet"),
        fuzz = gap("no coverage-guided fuzzer instruments PowerShell scripts"),
        deps = "`powershell` (no advisories)",
        doc = struct(tool = "pwsh", shard = "powershell_doc_shard"),
        dead_code = {"psscriptanalyzer": ["PSReviewUnusedParameter", "PSUseDeclaredVarsMoreThanAssignments"]},
    ),
    _language(
        "protobuf",
        bench = gap("schemas have no code to run"),
        fuzz = gap("schemas have no code to run"),
        deps = "none: schemas only, no packages",
        doc = struct(tool = "protoc", shard = "api_spec_protobuf_doc_shard"),
        dead_code = {"buf": ["IMPORT_USED"]},
    ),
    _language(
        "python",
        bench = "python_bench",
        fuzz = "python_fuzz_test",
        deps = "`uv`",
        unmanaged_reason = "uv is the supported manager",
        doc = struct(tool = "griffe", shard = "python_doc_shard"),
        dead_code = {"ruff": ["F401", "F841"]},
    ),
    _language(
        "qt",
        dead_code = {"qmllint": ["UnusedImports"]},
    ),
    _language(
        "rego",
        dead_code = {"opa": ["unused imports", "unused local assignments"], "regal": ["unused-output-variable"]},
    ),
    _language(
        "rst",
        dead_code = gap("prose; it declares no code"),
    ),
    _language(
        "ruby",
        bench = "ruby_bench",
        fuzz = _unbuilt("ruzzy"),
        deps = "`ruby`",
        doc = struct(tool = "yard", shard = "ruby_doc_shard"),
        dead_code = {"rubocop": ["Lint/UselessAssignment"]},
    ),
    _language(
        "rust",
        bench = "rust_bench",
        fuzz = "rust_fuzz_test",
        deps = "`cargo`",
        doc = struct(tool = "rustdoc", shard = "rust_docs_site"),
        dead_code = {"rustc": ["dead_code"]},
    ),
    _language(
        "scala",
        bench = "scala_bench",
        fuzz = "scala_fuzz_test",
        deps = "`maven`",
        doc = struct(tool = "scaladoc", shard = "scala_doc_shard"),
        dead_code = {"scalac": ["-Wunused"]},
    ),
    _language(
        "shell",
        dead_code = {"shellcheck": ["SC2034"]},
    ),
    _language(
        "sql",
        dead_code = {"sqlfluff": ["AL05", "ST03"]},
    ),
    _language(
        "starlark",
        dead_code = {"buildifier": ["unused-variable"]},
    ),
    _language(
        "svelte",
        bench = gap("a component is not a program; use `typescript_bench` for the code it imports"),
        fuzz = gap("a component is not a program; use `typescript_fuzz_test` for the code it imports"),
        deps = "`npm`",
        doc = struct(tool = "svelte2tsx", shard = "svelte_doc_shard"),
        dead_code = {"eslint": ["@typescript-eslint/no-unused-vars"]},
    ),
    _language(
        "swift",
        bench = "swift_bench",
        fuzz = "swift_fuzz_test",
        deps = "`swiftpm`",
        doc = struct(tool = "swift-symbolgraph-extract", shard = "swift_doc_shard"),
        dead_code = {"swiftlint": ["unused_closure_parameter", "unused_control_flow_label", "unused_enumerated", "unused_optional_binding", "unused_parameter", "unused_setter_value"]},
    ),
    _language(
        "terraform",
        dead_code = {"tflint": ["terraform_unused_declarations", "terraform_unused_required_providers"]},
    ),
    _language(
        "thrift",
        dead_code = gap("schemas only; `thrift` has no rule for an unused type"),
    ),
    _language(
        "toml",
        dead_code = gap("a data format; it declares no code"),
    ),
    _language(
        "typescript",
        bench = "typescript_bench",
        fuzz = "typescript_fuzz_test",
        deps = "`npm`",
        doc = struct(tool = "typedoc", shard = "typescript_doc_shard"),
        dead_code = {"eslint": ["@typescript-eslint/no-unused-vars"]},
    ),
    _language(
        "typst",
        dead_code = gap("`tinymist` has no rule for unused code"),
    ),
    _language(
        "vue",
        bench = gap("a component is not a program; use `typescript_bench` for the code it imports"),
        fuzz = gap("a component is not a program; use `typescript_fuzz_test` for the code it imports"),
        deps = "`npm`",
        doc = struct(tool = "vue-component-meta", shard = "vue_doc_shard"),
        dead_code = {"eslint": ["@typescript-eslint/no-unused-vars"]},
    ),
    _language(
        "wasi",
    ),
    _language(
        "xml",
        dead_code = gap("a data format; it declares no code"),
    ),
    _language(
        "yaml",
        dead_code = {"yamllint": ["anchors: forbid-unused-anchors"]},
    ),
    _language(
        "zig",
        bench = "zig_bench",
        fuzz = gap("the Zig fuzzer runs only under `zig build --fuzz`"),
        deps = "`zig_deps` (`" + LOCK_REGISTRY["zig"]["manifest"] + "` `.dependencies`, pinned by sha256)",
        doc = struct(tool = "zig std.zig.Ast", shard = "zig_doc_shard"),
        dead_code = {"zig_ast_check": ["unused local", "unused parameter"]},
    ),
]

def _view(field):
    return {lang.name: getattr(lang, field) for lang in LANGUAGES if getattr(lang, field) != None}

def _values(field):
    return {name: value for name, value in _view(field).items() if not hasattr(value, "reason")}

BENCH = _values("bench")
FUZZ = _values("fuzz")
DEPENDENCIES = _view("deps")
DEAD_CODE = _values("dead_code")
GAPS = {
    lang.name: {
        column: {"ours": getattr(lang, column).ours, "reason": getattr(lang, column).reason}
        for column in ["bench", "dead_code", "fuzz"]
        if hasattr(getattr(lang, column), "reason")
    }
    for lang in LANGUAGES
}

_ROW_NAMES = [row["name"] for row in ROWS]

PLATFORM_NOT_APPLICABLE = {
    name: manifest["unsupported"]
    for name, manifest in (LANGS | NON_LANGUAGES).items()
    if "unsupported" in manifest
} | {
    name: limit["unsupported"]
    for name, limit in LIMITS.items()
    if name in _ROW_NAMES
}
LIMITED_RULES = {
    limit["title"]: limit["unsupported"]
    for name, limit in LIMITS.items()
    if limit["platforms"] and name not in _ROW_NAMES
}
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
    "tools",
]

COMPILER_PROBES = {"gcc": "//cc/tests:identity_gcc", "llvm": "//cc/tests:identity", "msvc": "//cc/tests:identity_msvc"}

COMPILER_PLATFORM_PROBES = {
    "gcc": {"linux_arm64": "//cc/tests:identity_gcc_arm64_native"},
    "msvc": {"windows_arm64": "//cc/tests:identity_msvc_arm64_native"},
}

def support_matrix_inputs():
    """Returns the workflow files the reader opens."""
    return sorted({"//.github:workflows/" + workflow: True for row in ROWS for workflow in row.get("workflows", [])}.keys())
