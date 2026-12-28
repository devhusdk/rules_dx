# Prebuilt build design

This page fixes how a release-built tool or archive of `tool-prebuilts.md` is built.

## Release build

- One release job per qualified host builds the tool on a native runner from the tree's lock with the source target's hermetic toolchain.
- The source target stays in the tree as the job input. Two jobs build its recipe on each host. Rules and tests take the tool from the hub.
- Linux artifacts are static.
- The asset name is `dx-<tool>-<os>-<cpu>`. The attested manifest of the release lists its sha256.
- The registry `cli/prebuilt/tools.bzl` names the asset, and `@dx_prebuilt` serves the pinned download with the source target as its fallback.
- A third-party tool is marked `prebuilt` in the registry. A version release never ships it. It ships in its own release, named by the bytes it ships, and `cli/prebuilt/prebuilt.json` names that release and the sha256 of each platform's binary under `tools`, and the URLs every download tries in order, with `{release}` and `{asset}` filled in, under `urls`. Those pins apply whether or not `rules_dx` is the root module, so no normal build compiles the tool.
- `//tools/prebuilt:recipes` builds the host's prebuilt tools, one manual recipe per tool and platform named `<tool>_<key>`.
- A recipe builds its tool in the exec configuration of `FIXED_SETTINGS` in `tools/prebuilt/recipe.bzl`, so the shipped bytes do not depend on the command line. The rest of the exec configuration comes from `.dx/bazelrc`.
- A Linux recipe of a static family builds on the `musl` execution platform. A Haskell recipe on Linux adds `fully_static_link` to `features` in the configuration of the tool alone.
- On a macOS host a recipe compiles and links with `@llvm` and the pinned `@macos_sdk`, not with Xcode: `FIXED_SETTINGS` turns on `//cc/private/toolchain:macos_llvm`, which puts that toolchain ahead of the Xcode one. The Xcode of the runner image never reaches the shipped bytes or the cache keys.
- With that toolchain GHC merges a module's object with its C stub through the pinned Zig, because `ld64.lld` cannot write a merged object (`-r`). No other Haskell build fetches Zig.
- `FIXED_SETTINGS` also sets the minimum macOS of every recipe to `min_os` in `platforms/platforms.json`.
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
- `<recipe>_pin_test`, from `//tools/prebuilt:pin.bzl`, takes the recipe's ordinary cached build and fails when its sha256 is not the one `cli/prebuilt/prebuilt.json` pins, or when an archive's key is not the pinned key. A change to the shipped bytes fails until a dispatch pins the new file. A recipe without a pin fails too, and the message names the recipe, the platform and that dispatch.
- `tools/prebuilt/build.sh`, the only script that stages files to publish, builds the recipes of the host once without a remote, disk, repository or repository contents cache. Two jobs per host run it on separate runners.
  - `first` also runs `recipe_tests`. `second` builds in another output base with another `HOME`, `USER`, `LANG` and `TZ`, so a random value or a path of the host shows as a difference.
  - Every `release` command takes both builds and fails when a file differs or is missing in one. The error names the tool, the platform, the file and both sha256s.
- The tools `rules_dx` writes ship with each version release and are pinned in `pins.bzl`. When `rules_dx` is the root module, they build from source.
- `--@rules_dx//config:prebuilt=false` builds every tool from source. The flag reaches the exec configuration, and every platform branch of a hub select matches only while it is `true`.
- Only the hub chooses between an upstream artifact and a release-built one; tool packages hold no `select()` over hosts.
- A core default is one alias into `@dx_tools`.

## Prebuilt archives

- `ARCHIVES` in `cli/prebuilt/tools.bzl` names each archive built from the patched tree, such as `dx-llvm-runtimes-<platform>.tar.zst`, and its platforms.
- `//tools/prebuilt:recipes` holds a recipe per archive platform, `llvm_runtimes_<platform>`, which builds `@llvm//prebuilt/runtimes:<platform>`. The Linux and Windows archives build on `linux_x86_64` and the macOS ones on `macos_arm64`. Each Windows platform has two archives: `windows_<cpu>_msvc` links the dynamic MSVC CRT, and `windows_<cpu>_msvc_static_crt` links the static CRT for builds with `static_link_msvcrt`, such as the exec tools of a Windows host. Each ships with its source bundle and licence texts and is built twice like a tool.
- `prebuilt.yml` publishes and pins an archive like a tool. Its entry under `tools` in `cli/prebuilt/prebuilt.json` also names, as `inputs_sha256`, the key that the recipe's `.SOURCE` records.
- The key is the SHA-256 of the llvm module version, the LLVM version and the patches of the root module's `llvm.prebuilt_runtimes` tag, which the llvm extension computes. A patch that can't change the runtimes goes only in the llvm override, and `<recipe>_pin_test` fails if it does change them. The extension takes the archives only when the pinned `inputs_sha256` is its own key, so a commit that changes a patch of the tag builds the runtimes from source until a dispatch pins archives of the new key.

- The `flang_rt` archive holds the trees of the pinned LLVM sources that flang-rt builds from, so a Fortran build does not download all of LLVM. Its key is the sha256 of those sources. A consumer takes it only when the keys match.
- The `portable_ruby` archives are the upstream Linux portable Ruby without the debug sections of its ELF files and static libraries. Their key is the upstream sha256s of `ruby/pins.json`, and they ship the source archives that file pins under `portable_ruby.sources`. A consumer takes them only when the keys match.
- The `source_files` archive has no key: it holds only pinned files. Every file a `pins.json` or `license.toml` pins there is also in this archive, at `<sha256>/<file name>`, with its licence text beside it when it is not one itself. `@dx_source_index` lists those files without a download, so a file that is not one of them, such as a pin of a consumer, never fetches the archive. `fetch_pinned` and `fetch_files` copy a file from `@dx_source_files` only when `SOURCES` in the archive names its URL. Any other file comes from its origin.
- `//cli/prebuilt:source_pins.bzl` derives the content from the pins data. `redistributable`, set to `false` in a `pins.json` pin or a `license.toml` text, keeps a file whose licence does not allow copies out of the archive. A new or changed pin on that host changes the archive and fails `source_files_any_pin_test` until a dispatch pins it. Write such a pin in a `pins.json`, not in a `.bzl` file, and pin the licence of a file that is not a licence text there too.
