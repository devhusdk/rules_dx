# Tool prebuilt design

This page fixes how dx supplies a quality tool on a host where upstream ships no usable binary.

## Hosts

- The qualified hosts are `linux_x86_64`, `linux_arm64`, `macos_arm64` and `windows_x86_64`.
- For `windows_arm64` the release natively builds `dx`, its launcher and runtime, `gazelle`, `go` and every other tool whose `platforms` in `cli/prebuilt/tools.bzl` include it. A tool without a `windows_arm64` build, such as deadnix, selene, topiary, progenitor or the Haskell tools, resolves to its `windows_x86_64` artifact and runs it emulated.
- A support row lists a host only when a matrix case ran there.
- An unlisted host carries an `unsupported` reason, and the tool attribute resolves to `dx_unavailable_tool` there, which prints that reason.

## One source per tool

- A tool comes from one source on all its platforms: the official program, or our own build. Never mix them.
- Its platforms are the platforms we support that the tool itself supports. Do not port a tool to a platform its project does not support. A platform is a gap only when the project supports it but ships no program for it.
- Use the official program when it runs on all these platforms, does what we need, and has no bug that crashes it, gives wrong output, or makes its output differ between runs or machines.
- Otherwise build it for all these platforms, from the pinned source plus our patches, and send each fix upstream. Go back to the official program once a release has the fixes and covers the platforms.
- Only a bug with none of these effects may wait for upstream.
- Libraries are fetched at a pinned version and patched when needed.
- Never copy third-party source into the repo.

## Source order

Each tool takes the first rule that applies.

1. **Fetch upstream.** The official program passes the rule above, and each binary is static or its ABI floor is inside the hub floor.
2. **Consumer build.** The tool belongs to a language family whose rule set the consumer loads and reads compiler output of the consumer's toolchain.
3. **Release build.** The tool is a core default, the official program does not pass the rule above, and the locked source builds with a hermetic toolchain.
4. **Unsupported.** The project does not support the host, the source does not build there, or its toolchain has no build for it.

## Fetch upstream

- The pin is the upstream URL plus the sha256 of the download and of its executable.
- `checksum_source` names what the download was compared with: the publisher's checksum when there is one, else the digest GitHub or npm lists for the file. It is `null` when nothing was compared. The updater stops when a locked download had a source and the new one has none; delete the entry from `lock.json` to accept that. A GitHub or npm digest proves that the file is the one the host serves, not who made it.
- A dynamically linked Linux binary records its ABI floor.
- A binary that fails the tool's smoke test is also unusable.
- An upstream asset whose name carries no CPU is pinned for one host only, after a matrix case ran there.

## Consumer build

- The build uses the family's toolchain and a lock checked into the tool package.
- The tool target lives under the language directory, never under `core/`.
- A host is supported when the family toolchain has a cell for it and a `build_test` plus a matrix case pass there.
- These tools are never prebuilt.

## Release build

- One release job per qualified host builds the tool on a native runner from the tree's lock with the source target's hermetic toolchain.
- The source target stays in the tree as the job input. Two jobs build its recipe on each host. Rules and tests take the tool from the hub.
- Linux artifacts are static.
- The asset name is `dx-<tool>-<os>-<cpu>`. The attested manifest of the release lists its sha256.
- The registry `cli/prebuilt/tools.bzl` names the asset, and `@dx_prebuilt` serves the pinned download with the source target as its fallback.
- A third-party tool is marked `prebuilt` in the registry. A version release never ships it. It ships in its own release, named by the bytes it ships, and `cli/prebuilt/prebuilt.json` names that release and the sha256 of each platform's binary under `tools`, and the URLs every download tries in order, with `{release}` and `{asset}` filled in, under `urls`. Those pins apply whether or not `rules_dx` is the root module, so no normal build compiles the tool.
- `//tools/prebuilt:recipes` builds the host's prebuilt tools, one manual recipe per tool and platform named `<tool>_<key>`.
- A recipe builds its tool in the exec configuration of `FIXED_SETTINGS` in `tools/prebuilt/recipe.bzl`, so the shipped bytes do not depend on the command line. The rest of the exec configuration, such as the base `host_features`, the Windows static CRT and the linker wrapper, comes from `.dx/bazelrc`, which every host's build reads.
- A Linux recipe of a static family builds on the `musl` execution platform. A Haskell recipe on Linux adds `fully_static_link` to `features` in the configuration of the tool alone, because `host_features` would also reach the exec tools that build it.
- On a macOS host a recipe compiles and links with `@llvm` and the pinned `@macos_sdk`, not with Xcode: `FIXED_SETTINGS` turns on `//cc/private/toolchain:macos_llvm`, which puts that toolchain ahead of the Xcode one. The Xcode of the runner image therefore does not reach the shipped bytes or the cache keys.
- With that toolchain GHC merges a module's object with its C stub through the pinned Zig, because `ld64.lld` cannot write a merged object (`-r`). No other Haskell build fetches Zig.
- `FIXED_SETTINGS` also sets the minimum macOS of every recipe to `min_os` in `platforms/platforms.json`. The rc files set it only on a macOS host, so a Linux host would build for another version.
- `recipe_tests` checks each recipe of the host: the actions of a recipe built under a command line of leaked target and host flags equal those under a plain one.
- `recipe_tests_no_xcode`, on a macOS host, fails when an action of any recipe names an Xcode in its environment.
- A recipe writes four assets:
  - `<asset>`: the binary.
  - `<asset>.source.tar.gz`: every source file the recipe's targets list, under its repo name, plus `<asset>.SOURCE`. Prebuilt imports such as GHC's libraries and toolchains, including the macOS SDK a Rust rule links against through `macos_sdkroot`, are left out.
  - `<asset>.licenses.tar.gz`: each licence text in the closure, under its repo name. A text is a source file named like a licence, or a text of the `package_metadata` of a target in the closure. A crate or Cabal package whose archive ships no text takes the texts of its `license.toml` `[[inventory]]` entry, which `@dx_inventory_texts` fetches and the bundle checks against their sha256.
  - `<asset>.SOURCE`: the recipe, each fixed setting, each repo of the closure, and an `unlicensed <repo>` line for each repo still without a licence text.
- Package metadata gives the other repos their texts:
  - A `pinned_archive`, such as a `dx_pins` archive, with `license` set writes a `package_metadata` and a `license` per text into the fetched repo, and makes it the repo's default. `license_texts` names the texts when they are not the licence-named files at the root.
  - A Bazel module whose targets carry no metadata, such as `rules_go`, `rules_rust`, `gazelle` and `elfutils`, gets it from a patch in `patches/`, and a `build_file` overlay such as tree-sitter's declares its own.
- `<recipe>_pin_test`, from `//tools/prebuilt:pin.bzl`, takes the recipe's ordinary cached build and fails when its sha256 is not the one `cli/prebuilt/prebuilt.json` pins, or when an archive's key is not the pinned key. A change that alters the shipped bytes therefore turns the check job red until a dispatch pins the new file. A recipe without a pin fails too, and the message names the recipe, the platform and that dispatch.
- `tools/prebuilt/build.sh`, the only script that stages files to publish, builds the recipes of the host once without a remote, disk, repository or repository contents cache. Two jobs per host run it at the same time on separate runners, so neither can touch the other's files, and a cache entry that a branch job wrote reaches neither.
  - `first` also runs `recipe_tests`. `second` builds in another output base with another `HOME`, `USER`, `LANG` and `TZ`, so a random value or a path of the host shows as a difference.
  - Every `release` command takes both builds and fails when a file differs or is missing in one. The error names the tool, the platform, the file and both sha256s.
- The tools `rules_dx` writes ship with each version release and are pinned in `pins.bzl`. When `rules_dx` is the root module, they build from source.
- `--@rules_dx//config:prebuilt=false` builds every tool from source. The flag reaches the exec configuration, and every platform branch of a hub select matches only while it is `true`.
- Only the hub chooses between an upstream artifact and a release-built one; tool packages hold no `select()` over hosts.
- A core default is one alias into `@dx_tools`.

## Prebuilt releases

The releases live in `devhusdk/rules_dx_prebuilts`, so the version releases of `rules_dx` stay a short list. `.github/workflows/prebuilt.yml` builds the recipes of a branch, publishes their assets there and pushes the pins to the branch: `gh workflow run prebuilt.yml --ref main -f branch=<branch>`. The run uses the workflow of `main`, and `//tools/prebuilt:release` does each step.

- `resolve` turns the branch into one commit, which every later job uses. It refuses a run on another ref than `main`, and `main` as the branch: pins reach `main` through a pull request. It reads the name of the release repository from `urls` in `main`'s `cli/prebuilt/prebuilt.json`.
- `app` stops the run before any build when the update App cannot write the prebuilt repository. The error tells a wrong key, a missing installation and a missing permission apart and names the page and setting for each.
- `build` runs the branch's code: two jobs on every CI host each build the host's recipes with `build.sh` and stage their assets.
- `gather` runs `release plan` of the branch, built without the remote cache. It compares both builds of every file. It refuses the assets when a tool lacks one or its `.SOURCE` has an `unlicensed` line. The plan names each asset's tool, platform and release, `prebuilt-<tool>-<digest>` from the sha256 of each asset, and lists the sha256 of every file.
- `check` runs only code of `main`, built without the remote cache, and holds no secret. `release check` compares both builds again, checks the plan against the files and lists the sha256 of every file as it computed them.
- `attest` signs the sha256 of every file that `check` listed, sources and licence texts included, in two attestations stored in `rules_dx`: the build provenance, which names the workflow run on `main`, and one of type `https://github.com/devhusdk/rules_dx/prebuilt-source/v1` with the branch and the commit that were built. It checks out nothing and runs before `publish`. It takes the list by the artifact ID that `check` returned, so an artifact that branch code uploads cannot replace it. A signature proves that both build jobs of this run, which run the code of that commit, handed over the same bytes. It does not prove that the commit was reviewed or what its code did to make them.
- `landing` runs `tools/prebuilt/landing.sh` of `main` and holds no secret. It merges the branch into the present `main` in a new worktree and builds `//tools/prebuilt:archive_inputs` there, the key of each prebuilt archive once the branch is merged. A conflict fails the job: merge `main` into the branch, then re-run the failed jobs, or dispatch again when `prebuilt.json` changed since the build. The error names which.
- `publish` is the only job that writes releases and pins. It runs only code of `main`, built without the remote cache that branch jobs can write, and it treats the plan and the assets as untrusted: `release publish` compares both builds again, since the branch can change the comparison that `gather` runs, computes every hash and release name again and stops at the first difference. It also takes the list that `attest` signed, by the same artifact ID, and refuses a file that the list lacks or names with another sha256, and a list that names a file it lacks, so it uploads no unsigned file.
  - A public release never changes. When it holds the built bytes, nothing happens. A different binary, or a missing file, fails the run before anything is created. A different source or licence bundle is kept and reported.
  - A missing release is created as a draft with all its files and becomes public only when GitHub reports the expected digest of each. A run that stops halfway leaves whole public releases and at most a draft, which the next run replaces. When GitHub limits the writes and names a time, the tool waits that long, 30 minutes in all, and sends the same request again. Any other refusal ends the run.
  - `release pin` then writes the pins on top of the branch, which may have moved since, with the update App token, so the push starts CI. If the branch changed the pins in the meantime, the job fails and pushes nothing: dispatch again. An archive built from another key than `landing` computed, or one that `landing` does not list, keeps the pin it has, and the job warns about it, because either branch can change the archives while the run builds. An archive without a key that `landing` lists with one fails the job.
- Every job that downloads the two sets names the artifact of each host and build, never a wildcard: branch code runs in the build jobs and could upload another artifact that replaces files of a set. A set that lacks files stops `release plan`, `release check`, `release publish` and `release pin`.
- One `publish` runs at a time and one waits. GitHub cancels the waiting one when a third arrives: re-run that job, the builds stay.
- Only `app`, `publish` and the cleanup name the App secrets, in the `update-app` environment. No job that runs the branch's code does.
- Pins name public files only, so a pull request, `main` and a consumer download the same bytes from the same URL without a token.
- A pull request that changes `prebuilt.json` runs `.github/workflows/prebuilt-pins.yml`: `release attested` downloads every changed pin without a login, compares its sha256 and verifies its provenance, with read permissions only. A user runs the same check; `dx` does not verify at run time, because the pin already fixes the bytes:

  ```sh
  gh attestation verify <file> --repo devhusdk/rules_dx \
    --signer-workflow devhusdk/rules_dx/.github/workflows/prebuilt.yml \
    --source-ref refs/heads/main --deny-self-hosted-runners
  ```

  `--source-ref` rejects a signature that an edited workflow made on another branch. Add `--predicate-type https://github.com/devhusdk/rules_dx/prebuilt-source/v1 --format json` to read the commit that was built.

- A file is public before `main` pins it, so a branch that is never merged leaves releases behind. `.github/workflows/prebuilt-clean.yml` lists the ones that are older than 30 days and that `main`, a tag, a branch and an open pull request never pinned, in any file of any commit. It deletes them only when dispatched with `-f delete=true`. A shallow clone, a failed query or a history without the present pins ends the run before the first delete. Right before each deletion it reads the pins and the open pull requests again, and it stops while a run of `prebuilt.yml` has not finished. It takes no concurrency group of `publish`, because a run that joins a group cancels the one that waits in it.
- A version release rebuilds the pinned tools from scratch: the `prebuilt` job of `release.yml` runs both builds of `build.sh` on every host.
- The `prebuilt-verify` job gathers both builds of every host's assets and runs `release verify`. It fails when the builds differ, when an asset is not built, or when a tool's rebuilt sha256 differs from its pin in `cli/prebuilt/prebuilt.json`, naming the tool and both sha256s. It also fails when a pinned release is not public in the repository that `urls` names, lacks a file, or holds a binary with another digest, so a version never ships a pin that a consumer cannot download. A source or licence bundle that differs is reported. Otherwise it writes `dx-prebuilt-sha256sums.txt`, the sha256 of each pinned binary.
- The `attest` job signs `dx-prebuilt-sha256sums.txt` with the release's other manifests, so `gh attestation verify` accepts each prebuilt binary the release pins, though the release does not ship it. `fill_pins` verifies only the version release's own assets.

## Prebuilt archives

- `ARCHIVES` in `cli/prebuilt/tools.bzl` names each archive built from the patched tree, such as `dx-llvm-runtimes-<platform>.tar.zst`, and its platforms.
- `//tools/prebuilt:recipes` holds a recipe per archive platform, `llvm_runtimes_<platform>`, which builds `@llvm//prebuilt/runtimes:<platform>`. The Linux and Windows archives build on `linux_x86_64` and the macOS ones on `macos_arm64`. Each Windows platform has two archives: `windows_<cpu>_msvc` links the dynamic MSVC CRT, and `windows_<cpu>_msvc_static_crt` links the static CRT for builds with `static_link_msvcrt`, such as the exec tools of a Windows host. Each ships with its source bundle and licence texts and is built twice like a tool.
- `prebuilt.yml` publishes and pins an archive like a tool. Its entry under `tools` in `cli/prebuilt/prebuilt.json` also names, as `inputs_sha256`, the key that the recipe's `.SOURCE` records.
- The key is the SHA-256 of the llvm module version, the LLVM version and the patches of the root module's `llvm.prebuilt_runtimes` tag, which the llvm extension computes. A patch that can't change the runtimes goes only in the llvm override, and `<recipe>_pin_test` fails if it does change them. The extension takes the archives only when the pinned `inputs_sha256` is its own key, so a commit that changes a patch of the tag builds the runtimes from source until a dispatch pins archives of the new key.

- The `dart_analyzer` archive holds the three Dart SDK packages that the summary analyzer is built from. Its key is the sha256 of the SDK source archive, the packages and the file selection. A consumer takes it only when the keys match. A patch to rules_dart makes that choice.
- The `flang_rt` archive holds the trees of the pinned LLVM sources that flang-rt builds from, so a Fortran build does not download all of LLVM. Its key is the sha256 of those sources. A consumer takes it only when the keys match.
- The `ldc_runtime` archive holds the files of the upstream LDC release that a D build reads beside our `ldc2`: `ldmd2`, `dub`, druntime, phobos, their imports and `etc/ldc2.conf`, with upstream's `LICENSE` and the notices in `d/private/toolchain/notices`. Its key is the sha256 of those releases and a hash of the file selection. A consumer takes it only when the keys match, and only the bootstrap of our own `ldc2` fetches the whole release.
- The `source_files` archive has no key: it holds only pinned files. `raw.githubusercontent.com` is not made for downloads, so every file a `pins.json` or `license.toml` pins there is also in this archive, at `<sha256>/<file name>`, with its licence text beside it when it is not one itself. `@dx_source_index` lists those files without a download, so a file that is not one of them, such as a pin of a consumer, never fetches the archive. `fetch_pinned` and `fetch_files` copy a file from `@dx_source_files` only when `SOURCES` in the archive names its URL. Any other file comes from its origin, so a new URL with an old `sha256` fails.
- `//cli/prebuilt:source_pins.bzl` derives the content from the pins data. `redistributable`, set to `false` in a `pins.json` pin or a `license.toml` text, keeps a file whose licence does not allow copies out of the archive. A new or changed pin on that host changes the archive and fails `source_files_any_pin_test` until a dispatch pins it. Write such a pin in a `pins.json`, not in a `.bzl` file, and pin the licence of a file that is not a licence text there too.

## Rule-set tools

This section applies once a language's rules are their own module (`layout.md`). Until then, the PHP, Lua and Qt tools live in `<lang>/private/tools/`.

A rule-set module (`rules_php`, `rules_lua`, `rules_qt`) builds its Rust tools with `@rules_dx//rust:defs.bzl`.

- Each rule-set release builds its Rust tools on `linux_x86_64`, `linux_arm64`, `macos_arm64`, `macos_x86_64`, `windows_x86_64` and `windows_arm64`.
- The asset name is `rules_<lang>-<tool>-<version>-<host>`. `rules_<lang>-sha256sums.txt` in the same release lists each asset's sha256.
- The rule-set extension pins each asset like `dx_prebuilt`, and a host with a pin fetches it.
- A host with no pin builds the tool from source with rules_dx's Rust and C toolchains. A root module that sets `from_source()` on the rule-set extension builds every host from source.
- A C or C++ tool that needs only the language's own C++ toolchain is built from source and never prebuilt.
- A fixture fetches each pinned tool on each host, and a `from_source()` fixture builds it.

## Licences

- Every redistributed asset ships the upstream licence text, and the artifact record names the licence and its source URL.
- When upstream ships no licence file, the repo ships a checked-in copy of the notice, and a test matches it against the pinned source.
- MPL-2.0 and BSD-3-Clause tools are redistributed unmodified, except `ldc2`, which is built with the patches in `patches/ldc`.
- GPL-3.0 and LGPL-3.0 tools are redistributed only with the exact source archive the binary was built from, published as an asset of the same release.
- A tool built with patches publishes them: its source archive holds the patched sources, and the `rules_dx` commit that its release names holds the patch files in `patches/`.

## Tools

`up` is fetch upstream, `rel` is release build, `own` is consumer build, `no` is unsupported.

| Tool              | Licence      | Upstream ships                                        | linux_x86_64 | linux_arm64 | macos_arm64 | windows_x86_64 |
| ----------------- | ------------ | ----------------------------------------------------- | ------------ | ----------- | ----------- | -------------- |
| nixfmt            | MPL-2.0      | one static Linux x86_64 binary                        | up           | rel         | rel         | no             |
| deadnix           | GPL-3.0      | source only                                           | rel          | rel         | rel         | rel            |
| selene            | MPL-2.0      | Linux x86_64, macOS and Windows x86_64 zips           | rel          | rel         | rel         | rel            |
| taplo             | MIT          | static Linux, macOS and Windows binaries              | rel          | rel         | rel         | rel            |
| kcov              | GPL-2.0      | source only                                           | rel          | rel         | no          | no             |
| zanuda            | LGPL-3.0     | source only                                           | rel          | rel         | rel         | no             |
| odoc              | ISC          | source only                                           | rel          | rel         | rel         | no             |
| ldc2              | BSD-3-Clause | Linux, macOS and Windows archives                     | rel          | rel         | rel         | rel            |
| weeder            | BSD-3-Clause | source only                                           | rel          | rel         | rel         | rel            |
| hlint             | BSD-3-Clause | Linux x86_64 and Windows x86_64 binaries              | up           | rel         | rel         | up             |
| ormolu            | BSD-3-Clause | Linux x86_64, macOS arm64 and Windows x86_64 binaries | up           | rel         | up          | up             |
| core Python tools | per wheel    | wheels on PyPI                                        | rel          | rel         | rel         | rel            |

- nixfmt: the executable depends on the `unix` package, so no Windows host is supported.
- selene: upstream zips lack the Lua 5.2 to 5.4 parsers. The default `std = "lua53+lua54"` (`lua/private/quality/selene.toml`) needs them, so every host is release-built from `@dx_selene_src`. Gate it on `//lua/tests:selene_smoke_test`.
- taplo: the upstream binaries exit before they write their last log lines, so findings are lost. `patches/taplo-common` flushes each line, so every host is release-built. Gate it on `//core/quality/tools/taplo/tests:findings_test`.
- zanuda and odoc read `.cmt` files of the consumer's OCaml. Neither has a Windows recipe yet. Both are built for the single pinned OCaml, so the binaries match the OCaml a consumer compiles with.
- ldc2: the upstream compiler writes different ELF objects from run to run. `patches/ldc` gives each module its own target machine. Every host that LDC supports and a D toolchain runs on is release-built from `@dx_d_ldc` and the pinned `@llvm-project`, for the x86 and AArch64 targets only and without LTO, PGO, LLD, plugins and compressed debug sections. LDC has no windows_arm64 compiler, so that host runs the windows_x86_64 one. The Linux binaries link glibc dynamically, because upstream's druntime and phobos do. The upstream compiler only builds ldc2; `ldmd2`, which starts the `ldc2` beside it, druntime and phobos stay upstream's, from the `ldc_runtime` archive. Gate it on `//d/tests:d_compile_rebuilt_identical_test` and the D conformance tests.
- weeder reads `.hie` files and is built with the consumer's GHC. `windows_arm64` is unsupported.
- hlint, ormolu and nixfmt: the prebuilt recipe builds `@haskell_<tool>_hackage` for each `rel` cell, against musl on linux arm64, and ships the licence texts of the locked source archive.
- Core Python tools: the `python-tools` job in `release-tools.yml` packs one `dx-<tool>-<python>-<host>.tar.gz` archive per tool and host: the tool's main script beside the wheels of its locked dependency closure in `uv.lock`, compiling nothing. `<python>` is the tag of `PYTHON_VERSION` in `core/modules/versions.bzl`, such as `cp312`, because native wheels load in that Python only. An archive never carries an interpreter. `dx_bundle_tool` runs every archive with the python-build-standalone interpreter of that version (`//python:interpreter`), so a consumer downloads one interpreter plus the wheels of the Python tools it runs. A consumer on a host with no archive, such as macos_x86_64, gets an unavailable stub and skips that tool.
