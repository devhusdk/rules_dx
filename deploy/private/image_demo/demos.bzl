"""The demo image of every binary rule and what it prints, or why a rule has none."""

visibility(["//deploy/private"])

BINARY_RULE_IMAGES = {
    "cc_binary": ("image_cc", "hello from cc"),
    "csharp_binary": ("image_dotnet", "hello from dotnet"),
    "cuda_binary": ("image_cuda", "saxpy n=1024 sum="),
    "d_binary": ("image_d", "hello from d"),
    "dart_binary": ("image_dart", "hello from dart"),
    "elixir_binary": ("image_elixir", "hello from elixir"),
    "erlang_binary": ("image_erlang", "hello from erlang"),
    "fortran_binary": ("image_fortran", "hello from fortran"),
    "fsharp_binary": ("image_fsharp", "hello from fsharp"),
    "go_binary": ("image_go", "hello from go"),
    "haskell_binary": ("image_haskell", "hello from haskell"),
    "java_binary": ("image_java", "hello from java"),
    "javascript_binary": ("image_node", "hello from node"),
    "julia_binary": ("image_julia", "hello from julia"),
    "julia_standalone_binary": ("image_julia_standalone", "Hello, julia!"),
    "kotlin_binary": ("image_kotlin", "hello from kotlin"),
    "lua_binary": ("image_lua", "hello from lua"),
    "ocaml_binary": ("image_ocaml", "hello from ocaml"),
    "perl_binary": ("image_perl", "hello from perl"),
    "php_binary": ("image_php", "hello from php"),
    "powershell_binary": ("image_powershell", "hello from powershell"),
    "python_binary": ("image_py", "hello from python"),
    "qt_cc_binary": ("image_qt", "hello from qt"),
    "ruby_binary": ("image_ruby", "hello from ruby"),
    "rust_binary": ("image", "hello from an oci image"),
    "scala_binary": ("image_scala", "hello from scala"),
    "swift_binary": ("image_swift", "hello from swift"),
    "typescript_binary": ("image_typescript", "hello from typescript"),
    "zig_binary": ("image_zig", "hello from zig"),
}

PROGRAM_IMAGES = {
    "erlang_escript_archive": ("image_escript", "hello from escript"),
}

BINARY_RULES_WITHOUT_IMAGE = {
    "oci_image_from_binary": "It builds the image itself.",
    "rust_wasm_bindgen_binary": "It makes a WebAssembly module for a JavaScript host, not a program to start.",
    "shell_binary": "A shell script needs a shell, and the base images have none.",
}

MANUAL_IMAGE_STARTS = ["julia_standalone_binary"]
