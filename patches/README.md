# Patches

This page helps you add, change or drop a patch that rules_dx applies to another Bazel module. A Bazel module is a dependency declared with `bazel_dep` in `MODULE.bazel`.

## Add a patch to a module

1. Put the patch file in `patches/<module>/`, for example `patches/rules_rust/my_fix.patch`.
   Start the file with two lines above the diff. `Upstream:` names the upstream pull request, or the issue when there is no pull request yet. `Why:` says on one line what the patch does and why rules_dx needs it:

   ```text
   Upstream: bazelbuild/rules_rust#4390
   Why: Clippy runs without path mapping when a flag names a generated file
   ```

   Name several upstream references with commas. An issue can stay next to its pull request; the fix counts as released when the pull requests and commits are. When the fix landed upstream without a pull request, name its commit with the full sha: `Upstream: aran/rules_flutter@b12fd3fbfb130bb1b90ba03c790f3a8ce101363f`. When the fix will never go upstream, say why: `Upstream: none (rules_dx only: gates the toolchains behind //config:toolchains_on)`. When the fix is ready for a repository but not posted there yet, name the repository as `held (owner/repo)`, alone or next to the refs for other repositories: `Upstream: bazelbuild/rules_rust#4100, held (hermeticbuild/rules_rust)`. The patch doesn't count as released while a part is held. A `bazelbuild/bazel-central-registry#N` ref counts as released once the pull request merges, so bump the module to the `.bcr.N` version it adds.

2. Add its label, such as `//patches:rules_rust/my_fix.patch`, to the `patches` list of the module's `single_version_override` in `MODULE.bazel`. A `rules_rust` patch goes in the `patches` list of the `rules_rust.patch` tag instead, because rules_rs creates the `rules_rust` repository. An `llvm` patch goes in `_LLVM_RUNTIMES_PATCHES`, whose text is part of the key of the prebuilt runtimes. If the patch can't change the runtimes, add it to the `llvm` override's own list instead, and the runtimes stay pinned.

dx is built with the patches that `MODULE.bazel` lists, so there is no other list to update.

A patch for a repository that rules_dx fetches itself, such as `rules_haskell`, goes in the `patches` list of that repository in `MODULE.bazel` or `core/quality/artifacts/pins.json`. rules_dx applies it, so consumers get it without a copy.

Bazel applies a `single_version_override` only in the root module and reads its patches from the root repository, so `dx generate --apply` copies the patches into a consumer's `third_party/rules_dx/`, writes the same overrides into `third_party/rules_dx/rules_dx.MODULE.bazel`, and includes that file from the consumer's `MODULE.bazel`.

When a module override patch only makes sense in the rules_dx repository itself, add the line `Scope: root` below its `Upstream:` line. `dx generate` then leaves the patch out of `rules_dx.MODULE.bazel`. The build fails when the line is on any other patch, below the start of the diff, or when a header has a key other than `Upstream`, `Why` and `Scope`.

A module whose `patches/<module>/` folder has its own `BUILD.bazel` uses the label `//patches/<module>:my_fix.patch`. An override cannot use `patch_cmds`; write a patch. A module that rules_dx depends on only as a `dev_dependency`, or has no `bazel_dep` on, is patched in a consumer only when its `MODULE.bazel` has a `bazel_dep` on it.

In a patch, write the rules_dx repository as `@@//`; `dx generate` rewrites it to `@@rules_dx+//` in the copy.

When the upstream fix is in a release rules_dx uses, delete the patch file and its label. `dx update --pr` does this when it bumps the module, and `dx check` warns about a patch whose fix is in the version you bump to. `bazel run //patches:upstream`, with a GitHub token in `GH_TOKEN`, prints each patch that needs a change.

A fix that belongs upstream is always a patch here, never rules_dx code. Only code that doesn't belong upstream goes in rules_dx itself.

## Patch a Python package

Put the patch in `patches/<package>/` with the same two header lines, and add its label to the `post_install_patches` of a `dx_quality_uv.override_package` tag in `MODULE.bazel`. The patch changes files of the installed package, with paths like `a/ansible/plugins/list.py`. It can't add or remove the files that the package ships.

## rules_rs and rules_rust

rules_rs fetches the `rules_rust` repository from its fork,
hermeticbuild/rules_rust, so rules_dx patches them in two places:

- A `patches/rules_rs/` patch goes in the `rules_rs` `single_version_override`. `dx generate` copies it into a consumer like any other override.
- A `patches/rules_rust/` patch goes in the `rules_rust.patch` tag with `strip = 1`. rules_rs reads that tag from every module, so consumers get the patch without a copy. rules_rs fails when two `rules_rust.patch` tags use different `strip` values, so a consumer's own tag uses `strip = 1` too.
- The upstream of a `rules_rust` patch is a hermeticbuild/rules_rust pull request. Drop the patch when you bump `rules_rs` to a release whose fork commit has it.
- `protobuf` `no_rules_rust.patch` keeps BCR `rules_rust` out of the module graph, so a build fetches only the fork.
