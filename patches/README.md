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
2. Add its label, such as `//patches/rules_rust:my_fix.patch`, to the `patches` list of the module's `single_version_override` in `MODULE.bazel`. A `rules_rust` patch goes in the `patches` list of the `rules_rust.patch` tag instead, because rules_rs creates the `rules_rust` repository.
3. Refresh `patches/overrides.bzl`, the patch list dx reads for `dx generate`:

   ```sh
   bazel run //patches:update_generated
   ```

A patch for a repository that rules_dx fetches itself, such as `rules_haskell`, goes in the `patches` list of that repository in `MODULE.bazel` or `core/quality/artifacts/pins.json`. rules_dx applies it, so consumers get it without a copy.

Bazel applies a `single_version_override` only in the root module and reads its patches from the root repository, so `dx generate --apply` copies the patches into a consumer's `third_party/rules_dx/`, writes the same overrides into `third_party/rules_dx/rules_dx.MODULE.bazel`, and includes that file from the consumer's `MODULE.bazel`.

Root-only entries (patches that only make sense in the rules_dx repository itself) are listed in `ROOT_ONLY_PATCHES` in `patches/users.bzl` and are not applied for users: `dx generate` leaves them out of `rules_dx.MODULE.bazel`.

Give the package of a module you patch for the first time `exports_files(glob(["*.patch"], allow_empty = True))` and a `patches` filegroup of the same glob. An override cannot use `patch_cmds`; write a patch. A module that rules_dx depends on only as a `dev_dependency`, or has no `bazel_dep` on, is patched in a consumer only when its `MODULE.bazel` has a `bazel_dep` on it.

In a patch, write the rules_dx repository as `@@//`; `dx generate` rewrites it to `@@rules_dx+//` in the copy.

When the upstream fix is in a release rules_dx uses, delete the patch file and its label, then run `bazel run //patches:update_generated` again. `dx update --pr` does this when it bumps the module, and `dx check` warns about a patch whose fix is in the version you bump to.

Some upstream fixes are carried as rules_dx code instead of a patch, such as extra toolchain args. Mark such a carry with a `# Upstream: owner/repo#N` comment line in its `BUILD.bazel` or `.bzl` file, above the code to delete. `bazel run //patches:upstream`, with a GitHub token in `GH_TOKEN`, reads these lines like patch headers and prints each one that needs a change. When the fix is in a release, bump the module and delete the carry and its marker.

## rules_rs and rules_rust

rules_rs fetches the `rules_rust` repository from its fork,
hermeticbuild/rules_rust, so rules_dx patches them in two places:

- A `patches/rules_rs/` patch goes in the `rules_rs` `single_version_override`. `dx generate` copies it into a consumer like any other override.
- A `patches/rules_rust/` patch goes in the `rules_rust.patch` tag with `strip = 1`. rules_rs reads that tag from every module, so consumers get the patch without a copy. rules_rs fails when two `rules_rust.patch` tags use different `strip` values, so a consumer's own tag uses `strip = 1` too.
- The upstream of a `rules_rust` patch is a hermeticbuild/rules_rust pull request. Drop the patch when you bump `rules_rs` to a release whose fork commit has it.
- `protobuf` `no_rules_rust.patch` keeps BCR `rules_rust` out of the module graph, so a build fetches only the fork.
