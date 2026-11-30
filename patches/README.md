# Patches

This page helps you add, change or drop a patch that rules_dx applies to another Bazel module. A Bazel module is a dependency declared with `bazel_dep` in `MODULE.bazel`.

## Add a patch to a module

1. Put the patch file in `patches/<module>/`, for example `patches/rules_rust/my_fix.patch`, and add it to `exports_files` in that directory's `BUILD.bazel`.
   Start the file with an `Upstream:` line above the diff that names the upstream pull request, or the issue when there is no pull request yet:

   ```text
   Upstream: bazelbuild/rules_rust#4390
   ```

   Name several with commas. When the fix landed upstream without a pull request, name its commit with the full sha: `Upstream: aran/rules_flutter@b12fd3fbfb130bb1b90ba03c790f3a8ce101363f`. When the fix will never go upstream, say why: `Upstream: none (rules_dx only: gates the toolchains behind //config:toolchains_on)`. Every Monday `.github/workflows/patch-upstream.yml` checks these lines and opens an issue when an upstream fix is in a release, so you know which patch to drop. A `bazelbuild/bazel-central-registry#N` ref counts as released once the pull request merges, so bump the module to the `.bcr.N` version it adds.
2. Add its label, such as `//patches/rules_rust:my_fix.patch`, to the `patches` list of the module's `single_version_override` in `MODULE.bazel`.
3. Add a row to the table below. Leave the Version cell as it is; the next step fills it in.
4. Refresh the page:

   ```sh
   bazel run //patches:update_readme
   ```

   It copies each Version from `MODULE.bazel` and fails when a patch that `MODULE.bazel` applies is missing from this page, or a row names a patch that `MODULE.bazel` does not apply.

Bazel applies a `single_version_override` only in the root module, the one you run Bazel in, and reads its patches from the root repository. So `dx generate --apply` copies the patches into a consumer's `third_party/rules_dx/`, writes the same overrides into `third_party/rules_dx/rules_dx.MODULE.bazel`, and includes that file from the consumer's `MODULE.bazel`. Consumers get every patch here except those `patches/users.bzl` keeps for rules_dx:

- `ROOT_ONLY_MODULES` lists modules only rules_dx's own build uses.
- `ROOT_ONLY_PATCHES` lists patches that only work inside rules_dx.
- `OPT_IN_MODULES` lists modules a consumer gets patched only when its `MODULE.bazel` has a `bazel_dep` on them.

A new patched module goes in `USER_MODULES` or `ROOT_ONLY_MODULES`; the build fails until it is in one, and fails on an entry that matches no patch `MODULE.bazel` applies. Give its package a `patches` filegroup of `glob(["*.patch"], allow_empty = True)`. The Why cell of a row starts with `Root only.` exactly when consumers do not get its patch.

When the upstream fix is in a release rules_dx uses, delete the patch file, its label, its row and its `patches/users.bzl` entries, then run `bazel run //patches:update_readme` again. `dx update --pr` does this when it bumps the module, and `dx check --affected` warns about a patch whose fix is in the version you bump to.

Some upstream fixes are carried as rules_dx code instead of a patch, such as extra toolchain args. Mark such a carry with a `# Upstream: owner/repo#N` comment line in its `BUILD.bazel` or `.bzl` file, above the code to delete. The weekly check reads these lines like patch headers. When the fix is in a release, bump the module and delete the carry and its marker.

## Patches in MODULE.bazel overrides

| Module | Version | Patches | Why |
| --- | --- | --- | --- |
| `rules_rust` | 0.75.0 | `clippy_metadata_inputs.patch` | clippy reads dependency `.rmeta` |
| `rules_rust` | 0.75.0 | `pipelined_rmeta_path.patch` | The full rustc action writes its own `.rmeta` so it does not hit the read-only one from the metadata action (bazelbuild/rules_rust#3383; drop when a rules_rust release has it) |
| `rules_rust` | 0.75.0 | `msvc_pdb_output.patch` | MSVC `bin` and `cdylib` crates always declare their `.pdb`, since rustc writes it whatever the strip level (rust-lang/rust#115120); without it an opt build still succeeds, with no `pdb_file` output group. A crate whose `rustc_flags` pass `-Clink-arg=/DEBUG:NONE` declares none |
| `rules_rust` | 0.75.0 | `crate_universe_lazy_host_tools.patch` | `crate` hubs with a `lockfile` render from it without fetching `rust_host_tools` (cargo and rustc), unless a repin is requested or `CARGO_BAZEL_DIGEST_CHECK=1` is set, which CI preflight does |
| `rules_rust` | 0.75.0 | `cargo_toml_env_vars_flag.patch` | `--@rules_rust//cargo/settings:cargo_toml_env_vars` defaults to `False`: `cargo_toml_env_vars` writes an empty env file, so `cargo_toml_variable_extractor` and the 55 crates it needs are never fetched (drop when a rules_rust release has the flag) |
| `rules_rust` | 0.75.0 | `exec_scope_universal.patch` | `toolchain_linker_preference` and `use_default_shell_env` have `scope = "universal"`, so exec tools keep reading them under that flag, and `use_default_shell_env` defaults to `False` (drop when a rules_rust release has it) |
| `rules_rust` | 0.75.0 | `static_archive_link_arg.patch` | The trailing link flag of a native static library is its archive path, not `-l<name>`, so a `lib<name>.so` next to the archive is never linked when Rustc runs unsandboxed, as it does in the nested consumer tests under `--spawn_strategy=local` (bazelbuild/rules_rust#3993; drop when a rules_rust release has it). Consumers whose Rustc runs sandboxed, the default, never see the `.so`; the Native section of `rust/README.md` covers unsandboxed builds |
| `rules_rust` | 0.75.0 | `cargo_build_script_apple_deployment_target.patch` | Build scripts get `MACOSX_DEPLOYMENT_TARGET` and its per-OS siblings from the cc toolchain's `-target` triple, so cc-rs does not add an SDK-derived `-mmacosx-version-min=` that clashes with it under `-Werror` (drop when a rules_rust release has it). Consumers get `common:macos --action_env=MACOSX_DEPLOYMENT_TARGET=14.0` from the dx preset. |
| `rules_rust` | 0.75.0 | `crate_universe_module_labels.patch` | Crate hub lockfiles pin the root module's own labels as `@@<module>+//`, so the pinned lockfile resolves when rules_dx is a dependency; the root build reads them back as `@@//` |
| `rules_rust` | 0.75.0 | `windows_exec_foreign_target_cc_linker.patch` | A generated `rust_toolchain` with a Windows exec triple and a non-Windows target triple sets `linker_preference = "cc"`, so those targets link through the cc toolchain |
| `rules_rust` | 0.75.0 | `msvc_stdlib_ntdll.patch` | The MSVC stdlib link flags that a Rust static library passes to its C and C++ dependents include `ntdll.lib` and `kernel32.lib`, so a `cc_test` linking a Rust `staticlib` resolves the `Nt*` imports of `std` (bazelbuild/rules_rust#4376; drop when a rules_rust release has it). |
| `rules_rust` | 0.75.0 | `build_script_sorted_cfgs.patch` | A build script's `--cfg` flags are sorted before they go into `_bs.flags`, so a script that prints them in hash order, such as `winapi` 0.3.9, gives the same flags file and the same crate on every build |
| `rules_rust` | 0.75.0 | `build_script_debug_info.patch` | A build script's `DEBUG` follows the compilation mode's rustc `debuginfo`, as Cargo sets it, so in fastbuild cc-rs builds C objects without debug info; their absolute object paths (the macOS N_OSO entry of a canonicalized rlib, the Windows CodeView object name) no longer reach the binary |
| `rules_rust` | 0.75.0 | `toolchain_linker_wrapper.patch` | `--@rules_rust//rust/settings:toolchain_linker_wrapper` names a file that `rust_toolchain` passes to rustc as its linker, analysed in the toolchain's configuration, while `rust_toolchain.linker` stays in the sysroot. On Windows, `.bazelrc` sets it to `msvc_link` for MSVC targets, so every Rust link drops the build directory from the PE and PDB. The flag has universal scope, so exec tools link through `msvc_link` too; `msvc_link` resets it and links with `rust-lld` and no PDB |
| `rules_rust` | 0.75.0 | `rust_analyzer_rustc_lib.patch` | The rust-analyzer toolchain carries `rustc_lib`, and `rust_analyzer_toolchain_alias` puts it in its runfiles, because `rust-analyzer` loads `librustc_driver` from `$ORIGIN/../lib`; without it the binary fails to start when only declared inputs of the toolchain repository are on disk |
| `rules_rust` | 0.75.0 | `toolchain_components.patch` | A Rust release is spread over shared repositories: `<name>__<channel>__rustc` (compiler and host standard library), `__cargo` and `__clippy`, with one `_tools` repository per target triple holding its standard library and the toolchain declarations. Clippy and rustdoc get toolchains of their own (`@rules_rust//rust/clippy:toolchain_type`, `@rules_rust//rust/rustdoc:toolchain_type`), so a build fetches Cargo only for build scripts and Clippy only for lint (bazelbuild/rules_rust#4354, bazelbuild/rules_rust#4397; drop when a rules_rust release has them) |
| `rules_rust` | 0.75.0 | `llvm_tools_on_demand.patch` | `llvm-tools` has a shared repository of its own, `<name>__<channel>__llvm-tools`, which a generated `rust_toolchain` takes only under `bazel coverage`, so other builds never fetch it (bazelbuild/rules_rust#4488) |
| `rules_rust` | 0.75.0 | `std_repository.patch` | Each target triple's standard library, the execution platform's included, is a repository of its own, `<toolchain>_std`, which the `rust_toolchain` names beside `<name>__<channel>__rustc`, so a cold build downloads and extracts the compiler and the standard library in parallel instead of in one repository after each other (bazelbuild/rules_rust#4490) |
| `rules_rust_wasm_bindgen` | 0.75.0 | `ring_clang_cl_aarch64_windows.patch` | Root only. The vendored `ring` 0.17.14 gets `patches/ring/clang_cl_aarch64_windows.patch`, so the `wasm-bindgen` build of ring on Windows on Arm compiles with the hermetic clang-cl instead of looking for `clang` on `PATH` (briansmith/ring#2803; drop when a rules_rust_wasm_bindgen release vendors a ring with it). |
| `rules_android` | 0.8.1 | `bundle_keystore_properties.patch` | App Bundles with key rotation: write the oldest-signer properties file instead of reading the removed `_bundle_keystore_properties` attribute. |
| `rules_android` | 0.8.1 | `java8_dex_runfiles.patch` | `build_java8_legacy_dex.sh` sets `JAVA_RUNFILES` to its own runfiles tree, as `d8_desugar.sh` does, so the `d8`, `r8` and `tracereferences` launchers it resolves through the runfiles manifest find their jars when the genrule runs unsandboxed. |
| `rules_android` | 0.8.1 | `public_bzl_library.patch` | `//rules:bzl` is public and `//android` has a public `bzl` `bzl_library` for `rules.bzl`, for `starlark_doc_extract` deps (drop when a rules_android release has it) |
| `rules_kotlin` | 2.4.21 | `kotlin_filegroup_android.patch` | The public `kotlin` filegroup includes `android.bzl`, for `starlark_doc_extract` deps (drop when a rules_kotlin release has it) |
| `rules_android` | 0.8.1 | `r8_globals_deterministic.patch` | The `desugar_globals` and `desugar_globals_classes` genrules run the global synthetics generator with `-Dcom.android.tools.r8.deterministicdebugging=1`, so the zip entry order is the same on every run |
| `grpc` | 1.85.4 | `upb_reflection_cc.patch` | Root only. Targets that depend on `@com_google_protobuf//upb/reflection` also depend on `upb/reflection:reflection_cc`, which has `def.hpp` and `message.hpp` from protobuf 37.0 on |
| `grpc` | 1.85.4 | `register_toolchains_dev.patch` | Root only. grpc registers its iOS simulator Python toolchain only when grpc is the root module, so toolchain resolution in rules_dx does not fetch the grpc repository |
| `protoc-gen-validate` | 1.3.3 | none | Root only. Raises grpc's protoc-gen-validate to its newest release |
| `rules_dart` | 0.10.0 | `windows_long_dill.patch` | On Windows `test_runner.dart` resolves the symlinked kernel snapshot before starting the test |
| `rules_dart` | 0.10.0 | `windows_copy_links.patch` | On Windows the module worker copies each declared input from its link target, because Dart's Windows file copy refuses a link as its source. |
| `rules_dart` | 0.10.0 | `cross_revision.patch` | A cross `dart compile` reads the SDK's `revision` even when `sdk_cache` has the target binaries, so it is an `aot_compile` input and the compile works where only declared inputs exist, such as remote execution. |
| `rules_dart` | 0.10.0 | `read_repos_not_reproducible.patch` | No repository that another repository reads while it is fetched is marked reproducible: pub files, the pub index and hubs, the pubspec reader and its packages, and SDK source packages. The pubspec reader downloads the Dart SDK archive itself instead of reading the SDK repository. So `--experimental_remote_repo_contents_cache` cannot fail a fetch with `Missing digest` after the remote cache drops a blob (bazelbuild/bazel#30218) |
| `rules_java` | 9.9.0 | `toolchains_gate.patch` | Root only. The default Java toolchain definitions have `target_settings = ["@@//config:toolchains_on", ...]` |
| `rules_flutter` | 0.2.0 | `lock_extension.patch` | The `flutter` extension is not reproducible, so a lockfile written on one host does not pin another |
| `rules_flutter` | 0.2.0 | `windows_golden_comparator.patch` | `flutter_test` stages the golden comparator as a copy, so a Windows kernel worker under `--remote_download_minimal` finds it on disk. |
| `rules_flutter` | 0.2.0 | `flutter_extension_loads.patch` | The `flutter` extension loads `DEFAULT_SDK_NAME` from `flutter/private/default_sdk.bzl` instead of `pub_extension.bzl`, so evaluating it loads no Apple, Swift or Android rules. |
| `rules_flutter` | 0.2.0 | `host_independent_extension.patch` | The `flutter` extension reads no host: the web SDK and toolchains repositories read the machine when they are fetched, so the one lockfile entry `lock_extension.patch` records serves every host |
| `rules_flutter` | 0.2.0 | `sdk_source_once.patch` | The pub extension extracts `packages/` of a Flutter release's source once, and every Flutter SDK package links its files from there, instead of each one extracting the whole source tarball. |
| `rules_flutter` | 0.2.0 | `read_repos_not_reproducible.patch` | No repository that another repository reads while it is fetched is marked reproducible: the pub index, stub packages, Swift packages, the SDK list and the Flutter source packages. The web SDK repository downloads its host's archives itself instead of linking another repository. So `--experimental_remote_repo_contents_cache` cannot fail a fetch with `Missing digest` (bazelbuild/bazel#30218) |
| `tar.bzl` | 0.10.9 | `bsdtar_not_reproducible.patch` | The bsdtar binary repositories are not marked reproducible, because pub and other repository rules run bsdtar while they are fetched. So `--experimental_remote_repo_contents_cache` cannot fail a fetch with `Missing digest` (bazelbuild/bazel#30218) |
| `rules_swift` | 4.3.0 | `windows_absolute_sdk.patch` | Windows Swift actions pass `-sdk` through the wrapper as an absolute path |
| `rules_swift` | 4.3.0 | `windows_swift_testing.patch` | The Windows toolchain puts the Swift Testing module and import library directories on the compile and link paths (bazelbuild/rules_swift#2020; drop when a rules_swift release has it) |
| `rules_swift` | 4.3.0 | `windows_unknown_vendor.patch` | Windows target triples use the `unknown` vendor |
| `rules_swift` | 4.3.0 | `xcode_select_absolute_path.patch` | The `system_sdk` extension runs `/usr/bin/xcode-select`, so Xcode discovery works with no host `PATH`. |
| `aspect_rules_js` | 3.6.1 | `manifest_only_runfiles.patch` | The `js_binary` bash launcher accepts a `RUNFILES_MANIFEST_FILE` at any path and builds its runfiles tree from the manifest when there is no runfiles directory beside it |
| `aspect_rules_js` | 3.6.1 | `hub_links_defs.patch` | The `npm_translate_lock` hub repo holds every package's links `defs.bzl`, so loading the hub's `defs.bzl` fetches no per-package `__links` repo (aspect-build/rules_js#3107) |
| `rules_python` | 2.5.1 | `install_name_tool.patch` | The macOS `python_repository` skips the LC_ID_DYLIB fixup, which needs `install_name_tool` on PATH, when `libpython` already names itself `@rpath/` |
| `rules_python` | 2.5.1 | `lock_extension.patch` | The `python` extension is not reproducible, so the lockfile keeps its result |
| `rules_python` | 2.5.1 | `host_independent.patch` | The `python` extension reads no host: each `_host` repo lists every platform's runtime and picks the host's when it is fetched, so the one lockfile entry `lock_extension.patch` records serves every host (bazel-contrib/rules_python#4598) |
| `rules_py` | 2.0.0-alpha.11 | `native_sdist_toolchain_flags.patch` | Native sdist builds get the cc toolchain flags (aspect-build/rules_py#1664). |
| `rules_py` | 2.0.0-alpha.11 | `pep517_msvc.patch` | PEP 517 builds find the MSVC toolchain on Windows (aspect-build/rules_py#1662). |
| `rules_py` | 2.0.0-alpha.11 | `venv_bin_files.patch` | The runtime sets `venv_bin_files`, so `java_binary` analyzes on Windows; there the venv's `python.exe` and DLLs are file symlinks and wheels join `sys.path` through `.pth` lines, so the launcher does not hit `CreateProcess failed` and wheel imports resolve (aspect-build/rules_py#1670). |
| `rules_py` | 2.0.0-alpha.11 | `host_interpreter_windows_arm64.patch` | rules_py can see its `python_3_13_aarch64_pc_windows_msvc` interpreter, so sdist builds load on Windows ARM64 hosts (aspect-build/rules_py#1677). |
| `rules_py` | 2.0.0-alpha.11 | `external_repo_pytest_paths.patch` | `py_pytest_main` finds `.pytest_paths` for targets in an external repository under `../<repo>/<package>` (aspect-build/rules_py#1679). |
| `rules_py` | 2.0.0-alpha.11 | `host_libc_glibc.patch` | The uv host repo reports glibc 2.28 on Linux without running `ldd` and libsystem 14.0 on macOS without running `sw_vers`, so it fetches where neither is on PATH (aspect-build/rules_py#1686). |
| `rules_py` | 2.0.0-alpha.11 | `win32_x86_32.patch` | The `win32` wheel tag matches `@platforms//cpu:x86_32`, so x86_64 Windows selects the `win_amd64` wheel (aspect-build/rules_py#1685). |
| `rules_py` | 2.0.0-alpha.11 | `uv_extensions_bzl.patch` | `@rules_py//uv:extensions` is a public `bzl_library` of `uv/extensions.bzl`, so `//tools/api` extracts `//python:extensions.bzl` (upstream-ready; drop when a rules_py release has it) |
| `rules_py` | 2.0.0-alpha.11 | `windows_runtime_libs.patch` | The Windows interpreter's runtime files include `libs/`, so MSVC sdist builds find `python3*.lib` to link against (aspect-build/rules_py#1700). |
| `rules_py` | 2.0.0-alpha.11 | `native_sdist_toolchain_env.patch` | Native sdist builds get the C++ toolchain's action env and execution requirements, so Xcode's `wrapped_clang` gets `DEVELOPER_DIR` and `SDKROOT` (aspect-build/rules_py#1704). |
| `avro-cpp` | 1.12.0.bcr.1 | `iterator.patch` | Missing std includes (`<iterator>`, `<memory>`, `<vector>`) with libc++, added to the headers that use them; `Exception.hh` includes `fmt/format.h` for fmt 12; `avrogencpp` header guards drop the time-seeded random suffix, so two runs write the same header. |
| `fmt` | 12.2.0.bcr.1 | none | Raises avro-cpp's fmt to a release with the libc++ include fix. Consumer fix: #6592 |
| `gcc_toolchain` | 0.13.0 | `sanitizer_spec.patch` | Ships `libsanitizer.spec` so GCC `-fsanitize=` links in the sandbox (upstream f0rmiga/gcc-toolchain#253) |
| `gcc_toolchain` | 0.13.0 | `runtime_libs.patch` | Exposes the GCC runtime libraries (libstdc++, libgcc) to link actions (upstream f0rmiga/gcc-toolchain#253) |
| `gcc_toolchain` | 0.13.0 | `target_identity_config.patch` | `cc_toolchain_config` takes `target_libc` and `target_system_name` and reports them instead of `local` (upstream: f0rmiga/gcc-toolchain#257, commit 08f057a; drop when a gcc_toolchain release has it) |
| `gcc_toolchain` | 0.13.0 | `target_identity_defs.patch` | Repository rule passes `target_libc` and `<arch>-linux-gnu` into the generated toolchain (upstream: f0rmiga/gcc-toolchain#257, commit 08f057a; drop when a gcc_toolchain release has it) |
| `gcc_toolchain` | 0.13.0 | `target_identity_extension.patch` | Module extension forwards `target_libc` and the target system name to the repository rule (upstream: f0rmiga/gcc-toolchain#257, commit 08f057a; drop when a gcc_toolchain release has it) |
| `gcc_toolchain` | 0.13.0 | `native_include_layout.patch` | `cxx_builtin_includes` lists the C++ include dirs from `include/c++` unless the toolchain ships `<target>-linux/include/c++`, on every target arch (upstream f0rmiga/gcc-toolchain#253) |
| `llvm` | 0.8.27 | `libunwind_copy.patch` | `libunwind.a` is a real copy of the runtime archive, not a symlink, so a build whose `bazel-out` was deleted while the action cache was kept does not fail with `libunwind.a is a dangling symbolic link`. The cause is a Bazel bug (bazelbuild/bazel#32451) that hits every symlink output; consumers get the fix from the Bazel release that has it, and rules_dx drops the patch when `.bazelversion` reaches that release. |
| `llvm` | 0.8.27 | `clang_cl_profile_no_mingw.patch` | `compiler-rt:profile` takes no mingw headers on the windows msvc ABI, so clang-cl's `stdint.h` `#include_next` finds the MSVC CRT (upstream: hermeticbuild/hermetic-llvm#970; drop when an llvm release has it). |
| `llvm` | 0.8.27 | `unwatched_overlay_inputs.patch` | `llvm-project` watches its patch and overlay tree once instead of recording each file, so a warm build reaches the repo contents cache hit in a few steps, not 37. Bazel fixes this for every module (bazelbuild/bazel#32483, cherry-pick bazelbuild/bazel#32781); consumers get the fix from the Bazel release that has it, and rules_dx drops the patch when `.bazelversion` reaches that release. |
| `llvm` | 0.8.27 | `lse_atomic_sources.patch` | The aarch64 builtins' `lse_<pat>_<size>_<model>.S` copies of `lse.S` are written when `llvm-project` is fetched, not 125 symlink actions per configuration (upstream: hermeticbuild/hermetic-llvm#922; drop when an llvm release has it). |
| `llvm` | 0.8.27 | `msvc_source_directories.patch` | The MSVC header and library subsets that clang-cl searches are aliases to directories `@msvc_runtime` writes when fetched, not `copy_to_directory` actions (upstream: hermeticbuild/hermetic-llvm#919; drop when an llvm release has it). |
| `llvm` | 0.8.27 | `stage0_runtime_features.patch` | Stage0 runtime objects reset the same features as the bootstrap transition, so they share one configuration: `//cli/process/...` configures about 71k targets on Linux instead of 84k (upstream: hermeticbuild/hermetic-llvm#925; drop when an llvm release has it). |
| `llvm` | 0.8.27 | `macos_sdk_resolve_symlinks.patch` | The macOS SDK repo copies file symlinks, drops dangling ones, and flattens each `.framework` to its `Versions/Current` contents when fetched, so the sysroot has no symlinks and each header has one path; each framework keeps its `.tbd` at `Versions/<version>/` so ld64.lld resolves re-exports by install name (upstream: hermeticbuild/hermetic-llvm#932; drop when an llvm release has it). |
| `llvm` | 0.8.27 | `msvc_fuzzer.patch` | The MSVC ABI accepts the `fuzzer` feature and stages `clang_rt.fuzzer*`; compiler-rt builds libFuzzer against libc++ headers without mingw headers; `asan` stays unsupported (upstream: hermeticbuild/hermetic-llvm#971; drop when an llvm release has it). |
| `llvm` | 0.8.27 | `msvc_coverage.patch` | The MSVC ABI accepts `coverage` and `llvm_coverage_map_format`, compiles with `-fprofile-instr-generate -fcoverage-mapping`, and stages `clang_rt.profile` under coverage; `gcc_coverage_map_format` stays unsupported (upstream: hermeticbuild/hermetic-llvm#975; drop when an llvm release has it). |
| `rules_foreign_cc` | 0.17.0 | `cmake_4_1_to_4_5.patch` | `CMAKE_MINORS` and `cmake_versions.bzl` list CMake 4.1 to 4.5 as upstream's generator writes them, which no rules_foreign_cc release has yet (drop when a rules_foreign_cc release has it) |
| `windows_support` | 0.4.1 | `host_tools.patch` | Opt-in `host_tools` tag keeps the MSVC compiler tools and Windows SDK `bin` (upstream: hermeticbuild/windows_support#19, which now proposes an opt-in `include_binaries`). Consumers get this patch through `@dx_windows_support`, which the `cc` extension loads; the root override serves `@llvm`'s `@msvc_runtime` and `@windows_sdk`. |
| `windows_support` | 0.4.1 | `rules_dx_hosts.patch` | `host_tools` is on by default under `rules_dx`, so `@dx_msvc` has `cl.exe`; child names match case-insensitively, since payload directory case differs from `Hostx64`. Consumers get this patch through `@dx_windows_support`, which the `cc` extension loads; the root override serves `@llvm`'s `@msvc_runtime` and `@windows_sdk`. |
| `windows_support` | 0.4.1 | `dx_msvc_layout.patch` | `@msvc_runtime` writes the MSVC header and library subsets that llvm's clang-cl toolchain searches and exposes them as `subdirectory` targets (upstream: hermeticbuild/windows_support#20 and PR #21; drop when a windows_support release has it). Consumers get this patch through `@dx_windows_support`, which the `cc` extension loads; the root override serves `@llvm`'s `@msvc_runtime` and `@windows_sdk`. |
| `windows_support` | 0.4.1 | `source_directory_headers.patch` | The Windows SDK `ucrt`, `shared`, `um` and `winrt` include targets give compiles one source directory each instead of about 4,000 loose headers, so Bazel caches their Merkle trees (upstream: hermeticbuild/windows_support#22 and PR #23; drop when a windows_support release has it). Consumers get this patch through `@dx_windows_support`, which the `cc` extension loads; the root override serves `@llvm`'s `@msvc_runtime` and `@windows_sdk`. |
| `windows_support` | 0.4.1 | `hostarm64_packages.patch` | `@msvc_runtime` selects the `Hostarm64` MSVC packages and their dependencies when `host_tools` is set. Consumers get this patch through `@dx_windows_support`, which the `cc` extension loads; the root override serves `@llvm`'s `@msvc_runtime` and `@windows_sdk`. |
| `llvm` | 0.8.27 | `mingw_coff_no_timestamp.patch` | Compiles on the mingw ABI pass `-mno-incremental-linker-compatible`, so each COFF object has a zero `TimeDateStamp` and two cold builds write the same objects and archives (drop when an llvm release has it). |
| `llvm` | 0.8.27 | `internal_symbolizer_linkmode.patch` | The sanitizer internal symbolizer and the LLVM libraries under it build once, not once for the static and once for the shared sanitizer runtimes, since the runtime linkmode no longer reaches them (drop when an llvm release has it). |
| `llvm` | 0.8.27 | `runtime_config_reset.patch` | The runtimes build in one configuration whatever the coverage settings of the targets that reach them, and the crt and other stage0 objects build once for the static and the shared runtimes, since the bootstrap transition pins the runtime linkmode (drop when an llvm release has it) |
| `llvm` | 0.8.27 | `runtime_go_race_reset.patch` | The runtimes build once, not again under a `go_test` with `race = "on"`, since the runtime transitions reset the rules_go race settings. Stays rules_dx only: it names rules_go settings by their canonical labels |
| `llvm` | 0.8.27 | `runtime_exec_configuration.patch` | Each runtime builds in the exec configuration of the target that reaches it, with that target's platform and macOS minimum OS, so a tool and a target of one platform share one runtime build (drop when an llvm release has it) |
| `windows_support` | 0.4.1 | `reproducible_extensions.patch` | `msvc_runtime` and `windows_sdk` are reproducible when their payloads are pinned by integrity, so `MODULE.bazel.lock` does not record them |
| `windows_support` | 0.4.1 | `dx_cc_extension.patch` | `msvc_runtime.bzl` and `windows_sdk.bzl` export the repository functions and configure attributes that the `cc` extension calls |
| `windows_support` | 0.4.1 | `license_ids.patch` | The `msvc_runtime` repository fails unless the accepted license ids file, from the `license` tag or the `cc` extension, lists `visual-studio-build-tools`, and reads no environment variable |
| `windows_support` | 0.4.1 | `pins.patch` | `msvc_runtime` reads the Visual Studio installer manifest URL and integrity from the `pins` file when it is set |
| `apple_support` | 2.12.0 | `gcov_gcno_file.patch` | `GCOV_GCNO_FILE` is set only when `gcov_gcno_file` is available, so `cc_common.get_environment_variables` without it (rules_go `cgo_context_data`, rules_rust build scripts) does not fail analysis on macOS under coverage (bazelbuild/apple_support#693, merged after 2.12.0; drop when an apple_support release has it). |
| `apple_support` | 2.12.0 | `toolchains_gate.patch` | Root only. The Apple C++ toolchains have `target_settings = ["@@//config:toolchains_on"]` |
| `apple_support` | 2.12.0 | `xcode_absolute_tools.patch` | Xcode and C++ toolchain discovery run `/usr/bin/env` and `/usr/bin/xcrun`, so they work with no host `PATH` (bazelbuild/apple_support#695, merged after 2.12.0; drop when an apple_support release has it). |
| `rules_apple` | 5.4.0 | `llvm_coverage_map.patch` | Under coverage, `register_binary_linking_action` requests `llvm_coverage_map_format` and disables `gcc_coverage_map_format`, as rules_swift does for its binaries, so bundles with Swift deps link the clang profile runtime (drop when a rules_apple release has it). |
| `elfutils` | 0.195 | `musl.patch` | Root only. libdwfl compiles without argp, fts and GNU `strerror_r` on musl, so `//tools/coverage/kcov:kcov_static` links fully static |
| `elfutils` | 0.195 | `aarch64_config.patch` | Root only. `lib/config.h` sets `HAVE_SYS_USER_REGS` on aarch64 Linux and `HAVE_USER_PACK_MASK` when the kernel headers are Linux 5.0 or later, so the aarch64 backend compiles (drop when an elfutils BCR overlay has it) |
| `rules_go` | 0.65.0 | `lazy_nogo.patch` | Toolchain registration does not load the Go rules, so builds without Go targets never fetch `@io_bazel_rules_nogo`. |
| `rules_go` | 0.65.0 | `root_sdk_toolchains.patch` | Other modules' Go SDKs register no toolchains for an exec platform the root SDK covers, so each configuration analyzes only the root SDK's Go toolchains |
| `rules_go` | 0.65.0 | `default_sdk_version.patch` | rules_go's `go_default_sdk` names its Go version in `MODULE.bazel` instead of reading it from `go.mod`, and `go.mod` is exported, so the `go_sdk` extension reads no file: a remote repo contents cache hit for `@rules_go` is not materialized just to evaluate it, which cost 0.8 to 3.4 s in the first command of a CI job. `//patches/rules_go/tests:default_sdk_version_test` keeps the version equal to the `toolchain` line of `go.mod` |
| `rules_go` | 0.65.0 | `tool_binary_gomaxprocs.patch` | `go_tool_binary` builds the builder, `pack` and `covdata` with `GOMAXPROCS=4` and reserves 4 cores for the action, instead of `GOMAXPROCS=1`, so a cold Go build compiles the builder in about a quarter of the time. `//patches/rules_go/tests:tool_binary_gomaxprocs_test` checks the action's `GOMAXPROCS` on every host. |
| `rules_oci` | 2.3.5 | `descriptor_image.patch` | On a Windows exec platform each layer descriptor action of `oci_image` gets its own `.bat` wrapper and lists `descriptor.sh` as a tool. |
| `rules_oci` | 2.3.5 | `descriptor_util.patch` | The Windows `.bat` wrapper takes a name and calls a script outside its own directory by its execroot path. |
| `rules_oci` | 2.3.5 | `image_index.patch` | `oci_image_index` wraps its shell launcher in a `.bat` on a Windows exec platform. |
| `rules_oci` | 2.3.5 | `image_index_blob.patch` | `oci_image_index` skips blobs already copied from a sibling image. |
| `rules_oci` | 2.3.5 | `image_layout.patch` | `oci_image` writes the base layout's `oci-layout` as a fresh file so regctl can rewrite it on Windows. |
| `aspect_bazel_lib` | 2.22.5 | `shadowed_toolchains.patch` | aspect_bazel_lib does not register the copy_directory, copy_to_directory and coreutils toolchains, whose types are aliases of bazel_lib's, so bazel_lib's toolchains are the only ones registered for them |

## Patches in rules_dx repository rules: elvis, rules_cuda, rules_d, rules_dotnet, rules_elixir, rules_erlang, rules_fortran, rules_haskell, rules_julia, rules_ocaml, rules_perl, rules_powershell, rules_ruby, rules_scala, rules_zig, windows_support

rules_dx applies these patches in its own repository rules, so consumers get them too and you need to do nothing: `lazy_format.patch` (elvis); `coverage_keep.patch`, `objdir_as_tempdir.patch`, `toolchain_type_alias.patch` (rules_cuda); `toolchain_type_alias.patch` (rules_d); `toolchain_type_alias.patch` (rules_fortran); `bootstrap_module.patch`, `toolchain_aliases.patch`, `toolchain_type_alias.patch`, `target_runtime.patch`, `fsharp_pdb_path.patch` (rules_dotnet); `coverage_wrapper_no_report.patch`, `hermetic_haskell.patch`, `cabal_rules.patch`, `cabal_mingw_transition.patch`, `cc_wrapper_windows_exe.patch`, `cc_toolchain_config_info.patch`, `cabal_llvm_ar.patch`, `cc_wrapper_darwin_ffi.patch`, `cabal_binary_dep_data.patch`, `cabal_static_exe.patch`, `cabal_ghcversion_relpath.patch`, `cc_wrapper_origin_rpath.patch`, `ghc_xcode_env.patch`, `llvm_backend.patch`, `toolchain_type_alias.patch`, `cabal_windows_relocatable.patch` (rules_haskell); `elixir_app_deps.patch`, `elixir_app_name.patch`, `relocatable_tree.patch`, `warnings_as_errors.patch`, `windows_ex_unit_test.patch`, `toolchain_type_alias.patch`, `relative_beam_paths.patch` (rules_elixir); `01_xrl_yrl.patch`, `02_tcw_tags.patch`, `03_auto_sname.patch`, `04_otp_tree.patch`, `05_windows_eunit_cover.patch`, `06_coverage_enabled.patch`, `07_windows_ct_cover.patch`, `08_nif_profile_per_library.patch`, `toolchain_type_alias.patch` (rules_erlang); `config_base_toml.patch`, `in_process_resolve_test.patch`, `locate_installed_package.patch`, `package_annotation_version.patch`, `template_action_input.patch`, `test_tmpdir_runfiles.patch`, `julia_1_13.patch`, `stable_precompile_paths.patch`, `fixed_heap_addresses.patch`, `stable_sysimage_paths.patch`, `toolchain_aliases.patch`, `toolchain_type_alias.patch`, `version_alias.patch` (rules_julia); `empty_glob.patch`, `hermetic_ocaml.patch`, `native_cc_env.patch`, `platform_alias.patch`, `static_cc_deps.patch`, `toolchain_type_alias.patch` (rules_ocaml); `manifest_only_runfiles.patch`, `toolchain_type_alias.patch` (rules_perl); `inline_runfiles_sh.patch`, `toolchain_type_alias.patch` (rules_powershell); `coverage.patch`, `rubyinstaller_archive.patch`, `toolchains_hub.patch`, `toolchain_aliases.patch`, `toolchain_type_alias.patch` (rules_ruby); `dx_bzl_srcs.patch`, `manifest_only_wrapper.patch`, `protobuf_repo_name.patch`, `toolchain_type_alias.patch`, `windows_coverage_launcher.patch` (rules_scala); `bazel_lib.patch`, `toolchain_type_alias.patch` (rules_zig).

## julia

`MODULE.bazel` patches the Julia 1.13.4 source archive for `//julia/private/runtime:libjulia_internal`: `deterministic_objectid.patch` gives a mutable object outside any image an `objectid` from a counter while Julia writes an image. `deterministic_image_fields.patch` takes a module's `build_id` from creation order, name and parent while Julia writes an image, zeroes the padding of a new `Core.Binding`, and keeps inference timings out of the image.

## kcov

`MODULE.bazel` patches the kcov v43 archive for `//tools/coverage/kcov`: `aslr.patch` keeps running when ASLR cannot be disabled, `elf_checksum_lock.patch` loads ELF sections before the checksum so elfutils built with locks does not deadlock, and `no_curl.patch` drops the libcurl dependency.

## libfuzzer_dotnet

`macos_section.patch` puts the extra counters of `libfuzzer-dotnet.cc` in `__DATA,__libfuzz_extra` on macOS. `snprintf.patch` replaces the deprecated `sprintf` call with `snprintf`. Both apply to the `dx_libfuzzer_dotnet` archive.

## capnproto

`dynamic_cstddef.patch` and `repo_relative_labels.patch` apply to the `dx_capnproto` source archive. `repo_relative_labels.patch` replaces the `@capnp-cpp//` labels in the Bazel files with repository-relative ones.

## ring (crate annotation)

`MODULE.bazel` patches ring 0.17.14's `build.rs` so it accepts clang-cl on
`aarch64-pc-windows-msvc` instead of looking for plain `clang`. A
second patch includes the fiat headers from the crate root, because cl.exe
opens `../../third_party/fiat/...` without collapsing the `..` parts and the
path passes 260 characters under the build script runfiles. Both are
applied to rules_dx's own `dx_crates` and are not exported to consumers: `clang_cl_aarch64_windows.patch`, `msvc_fiat_include_path.patch`.

## gomod-parser (crate annotation)

`MODULE.bazel` patches gomod-parser 0.6.0 so a require version followed
directly by `//` parses (baz-scm/gomod-parser#52) with `glued_comment.patch`. It is applied to
rules_dx's own `dx_crates` and needs nothing from consumers. Remove it once a
gomod-parser release after 0.6.0 carries the fix.

## gotreesitter (go_repository)

`MODULE.bazel` patches the `com_github_odvcencio_gotreesitter` `go_repository` with `embed.patch`. It is applied to rules_dx's own build and needs nothing from consumers.
