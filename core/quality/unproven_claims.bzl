"""The tool, class and platform claims that no test case proves yet."""

visibility(["//core/quality"])

_EVERY_PLATFORM = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"]

_NOT_LINUX_X86_64 = ["linux_arm64", "macos_arm64", "windows_arm64", "windows_x86_64"]

_WINDOWS = ["windows_arm64", "windows_x86_64"]

# Why: #20555 tracks the missing cases; these claims are older than the gate that asks for a case per class and platform.
UNPROVEN_CLAIMS = {
    "actionlint:lint": [
        (["github_workflow"], _NOT_LINUX_X86_64),
    ],
    "ast_grep:lint": [
        (["css", "javascript", "json", "json5", "jsonc", "jsx", "less", "python", "python_stub", "ruby", "scss", "tsx", "typescript"], _EVERY_PLATFORM),
    ],
    "bicep:format": [
        (["bicep"], _EVERY_PLATFORM),
    ],
    "biome:format": [
        (["javascript", "jsonc", "jsx", "tsx"], _NOT_LINUX_X86_64),
        (["typescript"], _EVERY_PLATFORM),
        (["json"], ["windows_arm64"]),
    ],
    "biome:lint": [
        (["javascript", "json", "jsx", "tsx", "typescript"], _NOT_LINUX_X86_64),
        (["jsonc"], _EVERY_PLATFORM),
    ],
    "buildifier:format": [
        (["starlark"], _NOT_LINUX_X86_64),
    ],
    "buildifier:lint": [
        (["starlark"], ["windows_arm64"]),
    ],
    "clang_format:format": [
        (["cpp"], _EVERY_PLATFORM),
    ],
    "container_structure_test:typecheck": [
        (["oci_image"], _NOT_LINUX_X86_64),
    ],
    "csharpier:format": [
        (["csharp"], _NOT_LINUX_X86_64),
    ],
    "docstrfmt:format": [
        (["rst"], _NOT_LINUX_X86_64),
    ],
    "fantomas:format": [
        (["fsharp"], _NOT_LINUX_X86_64),
    ],
    "fsharplint:lint": [
        (["fsharp"], _NOT_LINUX_X86_64),
    ],
    "google_java_format:format": [
        (["java"], _NOT_LINUX_X86_64),
    ],
    "javac:typecheck": [
        (["java"], _WINDOWS),
    ],
    "julia_format:format": [
        (["julia"], _NOT_LINUX_X86_64),
    ],
    "julialint:lint": [
        (["julia"], _NOT_LINUX_X86_64),
    ],
    "kotlinc:typecheck": [
        (["kotlin"], _WINDOWS),
    ],
    "ktfmt:format": [
        (["kotlin"], _NOT_LINUX_X86_64),
    ],
    "lychee:lint": [
        (["asciidoc", "html", "rst"], _EVERY_PLATFORM),
    ],
    "roslyn:lint": [
        (["csharp"], _NOT_LINUX_X86_64),
    ],
    "ruff:format": [
        (["python"], _NOT_LINUX_X86_64),
    ],
    "rustfmt:format": [
        (["rust"], _NOT_LINUX_X86_64),
    ],
    "scalac:typecheck": [
        (["scala"], _WINDOWS),
    ],
    "scalafix:lint": [
        (["scala"], _NOT_LINUX_X86_64),
    ],
    "scalafmt:format": [
        (["scala"], _NOT_LINUX_X86_64),
    ],
    "schema_check:typecheck": [
        (["json", "jsonc", "toml", "yaml"], ["linux_arm64", "macos_arm64", "windows_arm64"]),
        (["ansible", "api_spec", "api_spec_ref", "cloudformation", "github_workflow", "helm", "kubernetes"], _EVERY_PLATFORM),
    ],
    "shfmt:format": [
        (["shell"], _NOT_LINUX_X86_64),
    ],
    "sorbet:typecheck": [
        (["ruby"], ["linux_arm64", "macos_arm64"]),
    ],
    "sqlfluff:format": [
        (["sql"], ["windows_arm64"]),
    ],
    "sqlfluff:lint": [
        (["sql"], ["windows_arm64"]),
    ],
    "swift_format:format": [
        (["swift"], _WINDOWS),
    ],
    "swift_lint:lint": [
        (["swift"], _WINDOWS),
    ],
    "tombi:format": [
        (["toml"], _NOT_LINUX_X86_64),
    ],
    "tombi:lint": [
        (["toml"], _NOT_LINUX_X86_64),
    ],
    "topiary:format": [
        (["ocaml"], ["windows_arm64"]),
    ],
    "trivy_image_config:lint": [
        (["oci_image"], _NOT_LINUX_X86_64),
    ],
    "typos:lint": [
        (["toml"], _NOT_LINUX_X86_64),
        (["ansible", "api_spec", "asciidoc", "astro", "avro", "bicep", "c", "capnp", "cloudformation", "cmake", "cpp", "csharp", "css", "cuda", "d", "dart", "dockerfile", "elixir", "erlang", "flatbuffers", "fortran", "fsharp", "gherkin", "go_module", "graphql", "haskell", "helm", "html", "html_template", "java", "javascript", "jsonnet", "jsx", "julia", "kotlin", "kubernetes", "latex", "less", "lua", "make", "markdown", "mdx", "nix", "objc", "objcpp", "ocaml", "perl", "php", "pkl", "powershell", "protobuf", "python", "python_stub", "qml", "rego", "rst", "ruby", "scala", "scss", "shell", "sql", "starlark", "svelte", "swift", "terraform", "thrift", "tsx", "typescript", "typst", "vue", "xml", "yaml", "zig"], _EVERY_PLATFORM),
    ],
    "weeder:lint": [
        (["haskell"], ["linux_arm64", "macos_arm64"]),
    ],
    "zig_fmt:format": [
        (["zig"], _NOT_LINUX_X86_64),
    ],
    "zizmor:lint": [
        (["github_workflow"], _EVERY_PLATFORM),
    ],
}
