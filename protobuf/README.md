# Protocol Buffers

This directory helps you check `.proto` files and use them from other languages with rules_dx.
The [Protocol Buffers page](https://devhusdk.github.io/rules_dx/docs/languages/protobuf.html) shows setup, every rule and the tools dx runs.

## Declare a library

`dx generate` writes a `protobuf_library` for the `.proto` files of a directory:

```starlark
load("@rules_dx//protobuf:defs.bzl", "protobuf_library")

protobuf_library(
    name = "user_proto",
    srcs = ["user.proto"],
)
```

It takes the same attributes as `proto_library` from `@protobuf`. Use it wherever a
rule asks for a `proto_library`, such as in `java_proto_library`,
`typescript_proto_library` or the `deps` of another library.

## Check it

```sh
dx lint //api:user_proto
```

Use `dx format` or `dx typecheck` for the other checks.

To turn one check off for a target, add the tag `no-format`, `no-lint` or `no-typecheck`.

Each library also declares its checks as targets: `<name>.format`, `<name>.lint` and
`<name>.typecheck`. These names are reserved. If your `BUILD` file already has a target
with one of them, Bazel stops with an error that the name is already used. Rename your
target, or turn that check off with its tag.

dx also checks a `proto_library` that you load from `@protobuf`, but it has no `.format`,
`.lint` and `.typecheck` targets. To get them, change its load and its kind to
`protobuf_library`.
