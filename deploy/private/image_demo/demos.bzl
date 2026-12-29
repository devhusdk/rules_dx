"""The demo image of every binary rule, or why a rule has none."""

visibility(["//deploy/private"])

BINARY_RULE_IMAGES = {
    "cc_binary": "image_cc",
    "csharp_binary": "image_dotnet",
    "cuda_binary": "image_cuda",
    "d_binary": "image_d",
    "dart_binary": "image_dart",
    "elixir_binary": "image_elixir",
    "erlang_binary": "image_erlang",
    "fortran_binary": "image_fortran",
    "fsharp_binary": "image_fsharp",
    "go_binary": "image_go",
    "haskell_binary": "image_haskell",
    "java_binary": "image_java",
    "javascript_binary": "image_node",
    "julia_binary": "image_julia",
    "julia_standalone_binary": "image_julia_standalone",
    "kotlin_binary": "image_kotlin",
    "lua_binary": "image_lua",
    "ocaml_binary": "image_ocaml",
    "perl_binary": "image_perl",
    "php_binary": "image_php",
    "powershell_binary": "image_powershell",
    "python_binary": "image_py",
    "qt_cc_binary": "image_qt",
    "ruby_binary": "image_ruby",
    "rust_binary": "image",
    "scala_binary": "image_scala",
    "swift_binary": "image_swift",
    "typescript_binary": "image_typescript",
    "zig_binary": "image_zig",
}

BINARY_RULES_WITHOUT_IMAGE = {
    "oci_image_from_binary": "It builds the image itself.",
    "rust_wasm_bindgen_binary": "It makes a WebAssembly module for a JavaScript host, not a program to start.",
    "shell_binary": "A shell script needs a shell, and the base images have none.",
}
