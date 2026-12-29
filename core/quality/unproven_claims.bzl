"""The tool, class and platform claims that no test case proves yet."""

visibility(["//core/quality"])

_EVERY_PLATFORM = ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_arm64", "windows_x86_64"]

_NOT_LINUX_X86_64 = ["linux_arm64", "macos_arm64", "windows_arm64", "windows_x86_64"]

_WINDOWS = ["windows_arm64", "windows_x86_64"]

# Why: #20555 tracks the missing cases; these claims are older than the gate that asks for a case per class and platform.
UNPROVEN_CLAIMS = {
    "biome:format": [
        (["typescript"], _EVERY_PLATFORM),
    ],
    "biome:lint": [
        (["jsonc"], _EVERY_PLATFORM),
    ],
    "container_structure_test:typecheck": [
        (["oci_image"], _NOT_LINUX_X86_64),
    ],
    "fsharplint:lint": [
        (["fsharp"], _NOT_LINUX_X86_64),
    ],
    "javac:typecheck": [
        (["java"], _WINDOWS),
    ],
    "kotlinc:typecheck": [
        (["kotlin"], _WINDOWS),
    ],
    "lychee:lint": [
        (["asciidoc", "rst"], _NOT_LINUX_X86_64),
    ],
    "roslyn:lint": [
        (["csharp"], _NOT_LINUX_X86_64),
    ],
    "ruff:format": [
        (["python"], _NOT_LINUX_X86_64),
    ],
    "scalac:typecheck": [
        (["scala"], _WINDOWS),
    ],
    "schema_check:typecheck": [
        (["ansible", "api_spec", "api_spec_ref", "cloudformation", "github_workflow", "helm", "kubernetes"], _EVERY_PLATFORM),
    ],
    "sorbet:typecheck": [
        (["ruby"], ["linux_arm64", "macos_arm64"]),
    ],
    "trivy_image_config:lint": [
        (["oci_image"], _NOT_LINUX_X86_64),
    ],
    "typos:lint": [
        (["ansible", "api_spec", "asciidoc", "astro", "avro", "bicep", "c", "capnp", "cloudformation", "cmake", "cpp", "csharp", "css", "cuda", "d", "dart", "dockerfile", "elixir", "erlang", "flatbuffers", "fortran", "fsharp", "go_module", "graphql", "haskell", "helm", "html", "java", "javascript", "jsx", "julia", "kotlin", "kubernetes", "less", "lua", "make", "markdown", "mdx", "objc", "objcpp", "ocaml", "perl", "powershell", "protobuf", "python", "python_stub", "qml", "rego", "rst", "scala", "scss", "shell", "starlark", "svelte", "swift", "terraform", "thrift", "tsx", "typescript", "vue", "xml", "zig"], _EVERY_PLATFORM),
        (["api_spec_ref", "cue", "gherkin", "github_workflow", "html_template", "json5", "jsonc", "jsonnet", "jupyter", "latex", "nix", "pkl", "ruby", "sql", "toml", "typst", "yaml"], _NOT_LINUX_X86_64),
    ],
    "weeder:lint": [
        (["haskell"], ["linux_arm64", "macos_arm64"]),
    ],
}
