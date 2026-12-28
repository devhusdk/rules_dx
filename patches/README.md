# Patches

This page helps you add, change or drop a patch that rules_dx applies to
another Bazel module (a `bazel_dep` in `MODULE.bazel`). A fix that belongs
upstream is always a patch here, never rules_dx code.

## Add a patch to a module

1. Put the file in `patches/<module>/`, with two lines above the diff:

   ```text
   Upstream: bazelbuild/rules_rust#4390
   Why: Clippy runs without path mapping when a flag names a generated file
   ```

2. Add its label, such as `//patches:rules_rust/my_fix.patch`, to the `patches`
   list of the module's `single_version_override` in `MODULE.bazel`. A folder
   with its own `BUILD.bazel` uses `//patches/<module>:my_fix.patch`. Overrides
   can't use `patch_cmds`.

Exceptions:

- `rules_rust` patches go in the `rules_rust.patch` tag, see
  [below](#rules_rs-and-rules_rust).
- `llvm` patches go in `_LLVM_RUNTIMES_PATCHES`, which keys the prebuilt
  runtimes. A patch that can't change them goes in the `llvm` override's own
  list, so the runtimes stay pinned.
- A repository rules_dx fetches itself, such as `rules_haskell`, takes the patch
  in the `patches` list of that repository in `MODULE.bazel` or
  `core/quality/artifacts/pins.json`.

In a patch, write the rules_dx repository as `@@//`.

### What goes in `Upstream:`

Separate several references with commas.

| Situation                               | Value                                                  |
| --------------------------------------- | ------------------------------------------------------ |
| Pull request, or issue if there is none | `owner/repo#123`                                       |
| Fixed upstream without a pull request   | `owner/repo@<full sha>`                                |
| Not posted upstream yet                 | `held (owner/repo)`, alone or next to other references |
| Never going upstream                    | `none (rules_dx only: <why>)`                          |

A patch counts as released once its pull requests and commits are, and nothing
is `held`. A `bazelbuild/bazel-central-registry#N` reference counts once
merged, so bump the module to the `.bcr.N` version it adds.

### What consumers get

Bazel only reads overrides from the root module, so `dx generate --apply` copies
the patches into a consumer's `third_party/rules_dx/`, with the overrides in
`rules_dx.MODULE.bazel`, and includes it from their `MODULE.bazel`. A module
rules_dx only has as a `dev_dependency`, or not at all, is patched only if the
consumer has a `bazel_dep` on it.

For a patch that only makes sense in this repository, add `Scope: root` below
`Upstream:`. It is only valid on module override patches, and `Upstream`, `Why`
and `Scope` are the only header keys.

## Drop a patch

Once the fix is in the release rules_dx uses, delete the file and its label.
`dx update --pr` does this when it bumps the module, and `dx check` warns about
it. To list the patches that need a change:

```sh
GH_TOKEN=<token> bazel run //patches:upstream
```

## Patch a Python package

Put the patch in `patches/<package>/` with the same header, and add its label to
`post_install_patches` of a `dx_quality_uv.override_package` tag. It changes
installed files (paths like `a/ansible/plugins/list.py`) and can't add or
remove files.

## rules_rs and rules_rust

rules_rs fetches `rules_rust` from its fork, hermeticbuild/rules_rust.

- `patches/rules_rs/` patches go in the `rules_rs`
  `single_version_override`, like any other module.
- `patches/rules_rust/` patches go in the `rules_rust.patch` tag with
  `strip = 1`. Consumers get them without a copy, and their own tags must use
  `strip = 1` too.
- Send `rules_rust` fixes to hermeticbuild/rules_rust, and drop the patch when
  you bump `rules_rs` to a release that has it.
- `protobuf` `no_rules_rust.patch` keeps BCR `rules_rust` out of the module
  graph.
