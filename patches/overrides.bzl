"""Generated from MODULE.bazel by //patches:module_patches; refresh with `bazel run //patches:update_generated`."""

visibility("private")

OVERRIDES = json.decode("""[
  {
    "name": "rules_rs",
    "patch_strip": 1,
    "patches": [
      "rules_rs/msvc_stdlib_ntdll.patch",
      "rules_rs/stale_lock_fails.patch",
      "rules_rs/toolchain_target_settings.patch",
      "rules_rs/rust_lld_linker.patch",
      "rules_rs/wildcard_crate_annotation.patch",
      "rules_rs/workspace_member_outside_root.patch",
      "rules_rs/wasm_bindgen_ring_clang_cl.patch",
      "rules_rs/metadata_link_deps.patch",
      "rules_rs/miri_proc_macro_exec.patch",
      "rules_rs/crate_exports_macros.patch",
      "rules_rs/crate_env_export.patch",
      "rules_rs/uefi_target_constraint.patch",
      "rules_rs/bootstrap_toolchain_type.patch",
      "rules_rs/preview_tools_link_rustc_lib.patch",
      "rules_rs/sync_unwind_apple_aarch64.patch",
      "rules_rs/share_registry_spokes.patch",
      "rules_rs/registered_toolchains_lazy.patch",
      "rules_rs/patched_out_dependencies.patch",
      "rules_rs/crate_directories.patch",
      "rules_rs/crate_license_texts.patch"
    ],
    "version": "0.2.7"
  },
  {
    "name": "rules_cc",
    "patch_strip": 1,
    "patches": [
      "rules_cc/feature_set_update.patch",
      "rules_cc/msvc_action_tmp.patch",
      "rules_cc/proto_info_rules_dx.patch",
      "rules_cc/plain_string_fast_path.patch",
      "rules_cc/module_map_path_mapping.patch",
      "rules_cc/toolchain_runtime_rpath.patch",
      "rules_cc/toolchain_args_convert_once.patch",
      "rules_cc/parse_headers_main_repo.patch"
    ],
    "version": "0.2.31"
  },
  {
    "name": "rules_cc_autoconf",
    "patch_strip": 1,
    "patches": [
      "rules_cc_autoconf/cc_toolchain_type.patch"
    ],
    "version": "0.39.0"
  },
  {
    "name": "avro-cpp",
    "opt_in": true,
    "patch_strip": 1,
    "patches": [
      "avro-cpp/iterator.patch"
    ],
    "version": "1.12.0.bcr.1"
  },
  {
    "name": "gcc_toolchain",
    "opt_in": true,
    "patch_strip": 1,
    "patches": [
      "gcc_toolchain/sanitizer_spec.patch",
      "gcc_toolchain/runtime_libs.patch",
      "gcc_toolchain/target_identity.patch",
      "gcc_toolchain/native_include_layout.patch",
      "gcc_toolchain/reproducible_toolchain.patch",
      "gcc_toolchain/extracted_archive.patch"
    ],
    "version": "0.13.0"
  },
  {
    "name": "llvm",
    "patch_strip": 1,
    "patches": [
      "llvm/profile_wasi.patch",
      "llvm/msvc_source_directories.patch",
      "llvm/lse_atomic_sources.patch",
      "llvm/stage0_runtime_features.patch",
      "llvm/macos_sdk_resolve_symlinks.patch",
      "llvm/msvc_fuzzer.patch",
      "llvm/msvc_coverage.patch",
      "llvm/runtime_config_reset.patch",
      "llvm/runtime_exec_configuration.patch",
      "llvm/runtime_dx_settings_reset.patch",
      "llvm/prebuilt_runtimes.patch",
      "llvm/prebuilt_runtimes_toolchain.patch",
      "llvm/glibc_crt1_runtime_configuration.patch",
      "llvm/stage0_linkmode.patch",
      "llvm/runtime_consumer_reset.patch",
      "llvm/coverage_instrumentation_filter.patch",
      "llvm/version_tags.patch",
      "llvm/runtime_consumer_os_reset.patch",
      "llvm/runtime_reset_noop_features.patch",
      "llvm/glibc_include_order.patch",
      "llvm/path_mapping_tools.patch",
      "llvm/toolchain_reset.patch",
      "llvm/mingw_import_libraries_configuration.patch",
      "llvm/mingw_import_libraries_batched.patch",
      "llvm/consumer_path_mapping.patch",
      "llvm/prebuilt_runtimes_index_root.patch",
      "llvm/runtime_platform.patch",
      "llvm/prebuilt_runtimes_pins.patch",
      "llvm/package_metadata.patch",
      "llvm/prebuilt_runtimes_static_crt.patch",
      "llvm/runtime_consumer_debug_crt.patch",
      "llvm/with_cfg_fixed_values.patch",
      "llvm/runtime_consumer_exec_reset.patch",
      "llvm/unused_runtime_link_args.patch",
      "llvm/with_cfg_no_java_rules.patch"
    ],
    "version": "0.8.28"
  },
  {
    "name": "rules_foreign_cc",
    "opt_in": true,
    "patch_strip": 1,
    "patches": [
      "rules_foreign_cc/cmake_4_1_to_4_5.patch",
      "rules_foreign_cc/deterministic_ar.patch",
      "rules_foreign_cc/cmake_runtime_files.patch"
    ],
    "version": "0.17.0"
  },
  {
    "name": "windows_support",
    "patch_strip": 1,
    "patches": [
      "windows_support/host_tools.patch",
      "windows_support/rules_dx_hosts.patch",
      "windows_support/hostarm64_packages.patch",
      "windows_support/dx_msvc_layout.patch",
      "windows_support/dx_cc_extension.patch",
      "windows_support/asan_packages.patch",
      "windows_support/drop_downloads.patch",
      "windows_support/unused_msvc_files.patch"
    ],
    "version": "0.5.0"
  },
  {
    "name": "rules_python",
    "patch_strip": 1,
    "patches": [
      "rules_python/install_name_tool.patch",
      "rules_python/lock_extension.patch",
      "rules_python/host_independent.patch",
      "rules_python/cc_common_bzl_library.patch",
      "rules_python/registered_toolchains_lazy.patch"
    ],
    "version": "2.5.2"
  },
  {
    "name": "elfutils",
    "opt_in": true,
    "patch_strip": 1,
    "patches": [
      "elfutils/musl.patch",
      "elfutils/package_metadata.patch",
      "elfutils/unused_lock_result.patch"
    ],
    "version": "0.195.bcr.1"
  },
  {
    "name": "rules_m4",
    "opt_in": true,
    "patch_strip": 1,
    "patches": [
      "rules_m4/void_pure_attribute.patch"
    ],
    "version": "0.3.2"
  },
  {
    "name": "rules_go",
    "patch_strip": 1,
    "patches": [
      "rules_go/root_sdk_toolchains.patch",
      "rules_go/default_sdk_version.patch",
      "rules_go/tool_nogo_bootstrap.patch",
      "rules_go/pure_attribute_target_scope.patch",
      "rules_go/builder_cc_copy_windows.patch",
      "rules_go/stdlib_unrecorded_ldflags.patch",
      "rules_go/stdlib_without_tools.patch",
      "rules_go/package_metadata.patch",
      "rules_go/wasm_platforms.patch",
      "rules_go/cc_common_bzl_library.patch",
      "rules_go/registered_toolchains_lazy.patch"
    ],
    "version": "0.66.0"
  },
  {
    "name": "gazelle",
    "patch_strip": 1,
    "patches": [
      "gazelle/sdk_path_host_cache_only.patch",
      "gazelle/package_metadata_license.patch",
      "gazelle/no_exec_go_tools.patch",
      "gazelle/read_by_label.patch"
    ],
    "version": "0.54.0"
  },
  {
    "name": "rules_shell",
    "patch_strip": 1,
    "patches": [
      "rules_shell/shell_label.patch"
    ],
    "version": "0.10.0"
  },
  {
    "name": "apple_support",
    "patch_strip": 1,
    "patches": [
      "apple_support/registered_toolchains_lazy.patch",
      "apple_support/compile_path_mapping.patch",
      "apple_support/http_dmg_reproducible.patch",
      "apple_support/zip7_macos_x86_64.patch",
      "apple_support/host_actions_path_mapping.patch",
      "apple_support/shipped_xcode_locator.patch"
    ],
    "version": "2.14.0"
  },
  {
    "name": "rules_apple",
    "patch_strip": 1,
    "patches": [
      "rules_apple/llvm_coverage_map.patch",
      "rules_apple/registered_toolchains_lazy.patch",
      "rules_apple/python_explicit_init.patch"
    ],
    "version": "5.5.0"
  },
  {
    "name": "bazel_skylib",
    "patch_strip": 1,
    "patches": [
      "bazel_skylib/analysis_test_plain_transition.patch",
      "bazel_skylib/analysis_test_own_instrumented_files.patch"
    ],
    "version": "1.9.2"
  },
  {
    "name": "protobuf",
    "patch_strip": 1,
    "patches": [
      "protobuf/registered_toolchains_lazy.patch",
      "protobuf/no_rules_rust.patch",
      "protobuf/upb_encoder_clang_cl_arm64.patch",
      "protobuf/edition_defaults_python_reset.patch",
      "protobuf/descriptor_set_path_mapping.patch"
    ],
    "version": "37.1"
  },
  {
    "name": "grpc",
    "opt_in": true,
    "patch_strip": 1,
    "patches": [
      "grpc/no_checked_in_upb_includes.patch",
      "grpc/register_toolchains_dev.patch",
      "grpc/native_proto_plugins.patch",
      "grpc/proto_toolchain_protoc.patch"
    ],
    "version": "1.86.1.bcr.1"
  },
  {
    "name": "rules_java",
    "patch_strip": 1,
    "patches": [
      "rules_java/cc_common_bzl_library.patch",
      "rules_java/registered_toolchains_lazy.patch",
      "rules_java/jdk25_without_jmods.patch",
      "rules_java/ijar_path_mapping.patch"
    ],
    "version": "10.0.0"
  },
  {
    "name": "grpc-java",
    "opt_in": true,
    "patch_strip": 1,
    "patches": [
      "grpc-java/proto_lang_toolchain.patch",
      "grpc-java/prebuilt_plugin.patch",
      "grpc-java/register_toolchains_dev.patch"
    ],
    "version": "1.84.0"
  },
  {
    "name": "rules_android",
    "patch_strip": 1,
    "patches": [
      "rules_android/aar_actions_path_mapped.patch",
      "rules_android/bundle_keystore_properties.patch",
      "rules_android/create_system_jar_extract.patch",
      "rules_android/create_system_path_mapping.patch",
      "rules_android/databinding_generated_path.patch",
      "rules_android/desugar_entry_time.patch",
      "rules_android/dex_forwarded_deps.patch",
      "rules_android/java8_dex_runfiles.patch",
      "rules_android/jvm_no_initial_heap.patch",
      "rules_android/public_bzl_library.patch",
      "rules_android/python_explicit_init.patch",
      "rules_android/r8_globals_deterministic.patch",
      "rules_android/registered_toolchains_lazy.patch",
      "rules_android/sdk_from_toolchain.patch",
      "rules_android/unread_manifest_merger_log.patch",
      "rules_android/zipper_genrules.patch"
    ],
    "version": "0.8.2"
  },
  {
    "name": "rules_kotlin",
    "patch_strip": 1,
    "patches": [
      "rules_kotlin/registered_toolchains_lazy.patch",
      "rules_kotlin/options_capabilities_target.patch",
      "rules_kotlin/windows_shell_runfiles.patch",
      "rules_kotlin/utf8_environment.patch"
    ],
    "version": "2.5.0"
  },
  {
    "name": "bazel_lib",
    "patch_strip": 1,
    "patches": [
      "bazel_lib/windows_shell_runfiles.patch"
    ],
    "version": "3.9.0"
  },
  {
    "name": "rules_jvm_external",
    "patch_strip": 1,
    "patches": [
      "rules_jvm_external/rules_java_defs.patch",
      "rules_jvm_external/aar_import_on_demand.patch",
      "rules_jvm_external/stamp_compile_jar.patch",
      "rules_jvm_external/compile_jar_path_mapping.patch"
    ],
    "version": "7.2"
  },
  {
    "name": "bazel_features",
    "patch_strip": 1,
    "patches": [
      "bazel_features/fork_version.patch"
    ],
    "version": "1.58.0"
  },
  {
    "name": "rules_swift",
    "patch_strip": 1,
    "patches": [
      "rules_swift/windows_installer_extraction.patch",
      "rules_swift/windows_standalone_toolchain.patch",
      "rules_swift/windows_toolchain_registration.patch",
      "rules_swift/windows_msvc_runtime_library.patch",
      "rules_swift/registered_toolchains_lazy.patch",
      "rules_swift/module_map_output_root.patch",
      "rules_swift/windows_unused_files.patch",
      "rules_swift/configuration_free_outputs.patch"
    ],
    "version": "4.5.0"
  },
  {
    "name": "bazel_linux_packages",
    "patch_strip": 1,
    "patches": [
      "bazel_linux_packages/compressed_downloads.patch",
      "bazel_linux_packages/macos_host.patch"
    ],
    "version": "0.5.0"
  },
  {
    "name": "rules_dart",
    "patch_strip": 1,
    "patches": [
      "rules_dart/registered_toolchains_lazy.patch",
      "rules_dart/launcher_config_output_group.patch",
      "rules_dart/summary_analyzer_json.patch",
      "rules_dart/vm_service_snapshot.patch",
      "rules_dart/fetch_library_dependencies_in_parallel.patch",
      "rules_dart/fetch_pubspec_reader_inputs_in_parallel.patch"
    ],
    "version": "0.12.1"
  },
  {
    "name": "rules_flutter",
    "patch_strip": 1,
    "patches": [
      "rules_flutter/lock_extension.patch",
      "rules_flutter/dev_root_directories.patch",
      "rules_flutter/registered_toolchains_lazy.patch",
      "rules_flutter/fetch_spokes_in_parallel.patch",
      "rules_flutter/fetch_library_dependencies_in_parallel.patch",
      "rules_flutter/web_sdk_without_dart_bin.patch",
      "rules_flutter/dev_root_published_sky_engine.patch"
    ],
    "version": "0.4.1"
  },
  {
    "name": "tar.bzl",
    "patch_strip": 1,
    "patches": [
      "tar/package_metadata.patch"
    ],
    "version": "0.10.9"
  },
  {
    "name": "rules_oci",
    "patch_strip": 1,
    "patches": [
      "rules_oci/image_index_blob.patch",
      "rules_oci/image_layout.patch",
      "rules_oci/windows_wrappers.patch",
      "rules_oci/windows_shell_runfiles.patch",
      "rules_oci/windows_exec_copy.patch",
      "rules_oci/windows_push.patch",
      "rules_oci/windows_load.patch",
      "rules_oci/windows_script_command.patch",
      "rules_oci/registered_toolchains_lazy.patch"
    ],
    "version": "2.3.5"
  },
  {
    "name": "aspect_bazel_lib",
    "patch_strip": 1,
    "patches": [
      "aspect_bazel_lib/shadowed_toolchains.patch",
      "aspect_bazel_lib/windows_shell_runfiles.patch"
    ],
    "version": "2.22.5"
  },
  {
    "name": "rules_py",
    "patch_strip": 1,
    "patches": [
      "rules_py/pinned_pbs_index.patch",
      "rules_py/windows_venv_launcher.patch",
      "rules_py/cc_layer_path_mapping.patch",
      "rules_py/default_python_version.patch",
      "rules_py/registered_toolchains_lazy.patch",
      "rules_py/wheel_platform_floors.patch",
      "rules_py/stdlib_bytecode.patch",
      "rules_py/native_sdist_paths.patch"
    ],
    "version": "2.0.0-rc1"
  },
  {
    "name": "aspect_rules_js",
    "patch_strip": 1,
    "patches": [
      "rules_js/manifest_only_runfiles.patch",
      "rules_js/hub_links_defs.patch",
      "rules_js/extract_resource_set.patch",
      "rules_js/windows_shell_runfiles.patch",
      "rules_js/libc_select.patch",
      "rules_js/optional_platform_sources.patch",
      "rules_js/windows_drive_self.patch",
      "rules_js/windows_extract_in_repo.patch",
      "rules_js/coverage_report_dat.patch",
      "rules_js/coverage_source_maps.patch",
      "rules_js/coverage_runfiles_urls.patch",
      "rules_js/share_package_repos.patch",
      "rules_js/coverage_report_cjs.patch",
      "rules_js/hub_links_text.patch"
    ],
    "version": "3.6.1"
  },
  {
    "name": "aspect_rules_ts",
    "patch_strip": 1,
    "patches": [
      "aspect_rules_ts/exec_platform_os.patch",
      "aspect_rules_ts/validator_options_file.patch"
    ],
    "version": "3.10.1"
  },
  {
    "name": "aspect_rules_jest",
    "patch_strip": 1,
    "patches": [
      "aspect_rules_jest/coverage_workspace_paths.patch"
    ],
    "version": "0.26.0"
  },
  {
    "name": "aspect_tools_telemetry",
    "opt_in": true,
    "patch_strip": 1,
    "patches": [
      "aspect_tools_telemetry/lockfile_notice_fact.patch"
    ],
    "version": "0.5.1"
  },
  {
    "name": "rules_nodejs",
    "patch_strip": 1,
    "patches": [
      "rules_nodejs/registered_toolchains_lazy.patch"
    ],
    "version": "6.7.7"
  }
]""")
