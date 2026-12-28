# Tool prebuilt design

This page fixes how dx supplies a quality tool on a host where upstream ships no usable binary. `prebuilt-builds.md` covers how we build one, and `prebuilt-releases.md` how it is published.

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
- Never copy third-party source here.

## Source order

Each tool takes the first rule that applies.

1. **Fetch upstream.** The official program passes the rule above, and each binary is static or its ABI floor is inside the hub floor.
2. **Consumer build.** The tool belongs to a language family whose rule set the consumer loads and reads compiler output of the consumer's toolchain.
3. **Release build.** The tool is a core default, the official program does not pass the rule above, and the locked source builds with a hermetic toolchain.
4. **Unsupported.** The project does not support the host, the source does not build there, or its toolchain has no build for it.

## Fetch upstream

- The pin is the upstream URL plus the sha256 of the download and of its executable.
- `checksum_source` names what the download was compared with: the publisher's checksum when there is one, else the digest GitHub or npm lists for the file. It is `null` when nothing was compared. The updater stops when a download loses its source.
- A dynamically linked Linux binary records its ABI floor.
- A binary that fails the tool's smoke test is unusable.
- An upstream asset with no CPU in its name is pinned for one tested host.

## Consumer build

- The build uses the family's toolchain and a checked-in lock.
- The tool target lives under the language directory, never under `core/`.
- A host is supported when the family toolchain has a cell for it and a `build_test` plus a matrix case pass there.
- These tools are never prebuilt.

## Rule-set tools

This section applies to a rule-set module (`layout.md`).

- Each rule-set release builds its Rust tools on `linux_x86_64`, `linux_arm64`, `macos_arm64`, `macos_x86_64`, `windows_x86_64` and `windows_arm64`.
- The asset name is `rules_<lang>-<tool>-<version>-<host>`. `rules_<lang>-sha256sums.txt` in the same release lists each asset's sha256.
- The rule-set extension pins each asset like `dx_prebuilt`, and a host with a pin fetches it.
- A host with no pin builds the tool from source with rules_dx's Rust and C toolchains. A root module that sets `from_source()` on the rule-set extension builds every host from source.
- A C or C++ tool that needs only the language's own C++ toolchain is never prebuilt.
- Fixtures fetch each pinned tool on each host, and build it with `from_source()`.

## Licences

- Every redistributed asset ships the upstream licence text, and the artifact record names the licence and its source URL.
- When upstream ships no licence file, a checked-in copy of the notice ships, and a test matches it to the pinned source.
- MPL-2.0 and BSD-3-Clause tools are redistributed unmodified, except `ldc2`, which is built with the patches in `patches/ldc`.
- GPL-3.0 and LGPL-3.0 tools are redistributed only with the exact source archive the binary was built from, published as an asset of the same release.
- A patched tool publishes its patches: the source archive holds the patched sources, and the release names the `rules_dx` commit with the files in `patches/`.

## Tools

`up` is fetch upstream, `rel` is release build, `no` is unsupported.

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
- selene: upstream zips lack the Lua 5.2 to 5.4 parsers. Gate it on `//lua/tests:selene_smoke_test`.
- taplo: the upstream binaries lose findings. `patches/taplo-common` fixes that. Gate it on `//core/quality/tools/taplo/tests:findings_test`.
- zanuda and odoc read `.cmt` files, so both are built for the pinned OCaml. Neither has a Windows recipe.
- ldc2: the upstream compiler writes different objects from run to run, and `patches/ldc` fixes that. It is built for the x86 and AArch64 targets only, from `@dx_d_ldc` and the pinned `@llvm-project`. The Linux binaries link glibc dynamically, because upstream's druntime and phobos do. `ldmd2`, druntime and phobos stay upstream's, from the `ldc_runtime` archive. LDC has no windows_arm64 compiler, so that host runs the windows_x86_64 one. Gate it on `//d/tests:d_compile_rebuilt_identical_test` and the D conformance tests.
- weeder reads `.hie` files of the consumer's GHC, so on `windows_arm64` it runs the `windows_x86_64` build, as GHC does there.
- hlint, ormolu and nixfmt: the prebuilt recipe builds `@haskell_<tool>_hackage` for each `rel` cell, against musl on linux arm64, and ships the licence texts of the locked source archive.
- Core Python tools: the `python-tools` job in `release-tools.yml` packs one archive per tool and host, with the tool's script and the wheels of its `uv.lock` closure, and compiles nothing. An archive never carries an interpreter: `dx_bundle_tool` runs it with `//python:interpreter` of `PYTHON_VERSION`. A host with no archive skips that tool.
