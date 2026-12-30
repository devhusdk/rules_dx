"""Target-scoped real capability aspects over real adapters; refresh the GENERATED blocks with `bazel run //core/modules:update_lang_projections`."""

# BEGIN GENERATED LANG ASPECT LOADS
load("//ansible/private/quality:ansible.bzl", _ANSIBLE_MEMBER = "MEMBER", _real_ansible_format_aspect = "real_ansible_format_aspect", _real_ansible_lint_aspect = "real_ansible_lint_aspect")
load("//avro/private/quality:avro.bzl", _AVRO_MEMBER = "MEMBER", _real_avro_lint_aspect = "real_avro_lint_aspect", _real_avro_typecheck_aspect = "real_avro_typecheck_aspect")
load("//bicep/private/quality:bicep.bzl", _BICEP_MEMBER = "MEMBER", _real_bicep_format_aspect = "real_bicep_format_aspect", _real_bicep_lint_aspect = "real_bicep_lint_aspect")
load("//capnproto/private/quality:capnproto.bzl", _CAPNPROTO_MEMBER = "MEMBER", _real_capnp_lint_aspect = "real_capnp_lint_aspect", _real_capnp_typecheck_aspect = "real_capnp_typecheck_aspect")
load("//cc/private/quality:cc.bzl", _CC_MEMBER = "MEMBER", _CC_RECOGNIZER = "RECOGNIZER", _real_cc_format_aspect = "real_cc_format_aspect", _real_cc_lint_aspect = "real_cc_lint_aspect", _real_cc_typecheck_aspect = "real_cc_typecheck_aspect")
load("//cloudformation/private/quality:cloudformation.bzl", _CLOUDFORMATION_MEMBER = "MEMBER", _real_cloudformation_lint_aspect = "real_cloudformation_lint_aspect")
load("//cmake/private/quality:cmake.bzl", _CMAKE_MEMBER = "MEMBER", _real_cmake_format_aspect = "real_cmake_format_aspect", _real_cmake_lint_aspect = "real_cmake_lint_aspect")
load("//core/quality:families/core.bzl", _CORE_MEMBER = "MEMBER", _real_asciidoctor_lint_aspect = "real_asciidoctor_lint_aspect", _real_biome_format_aspect = "real_biome_format_aspect", _real_biome_lint_aspect = "real_biome_lint_aspect", _real_docstrfmt_format_aspect = "real_docstrfmt_format_aspect", _real_format_aspect = "real_format_aspect", _real_lint_aspect = "real_lint_aspect", _real_typecheck_aspect = "real_typecheck_aspect", _real_vale_lint_aspect = "real_vale_lint_aspect")
load("//core/quality:families/cue.bzl", _CUE_MEMBER = "MEMBER", _real_cue_format_aspect = "real_cue_format_aspect", _real_cue_typecheck_aspect = "real_cue_typecheck_aspect")
load("//core/quality:families/go_module.bzl", _GO_MODULE_MEMBER = "MEMBER", _real_go_module_format_aspect = "real_go_module_format_aspect")
load("//core/quality:families/html_template.bzl", _HTML_TEMPLATE_MEMBER = "MEMBER", _real_html_template_format_aspect = "real_html_template_format_aspect", _real_html_template_lint_aspect = "real_html_template_lint_aspect")
load("//core/quality:families/jsonnet.bzl", _JSONNET_MEMBER = "MEMBER", _real_jsonnet_format_aspect = "real_jsonnet_format_aspect", _real_jsonnet_lint_aspect = "real_jsonnet_lint_aspect")
load("//core/quality:families/jupyter.bzl", _JUPYTER_MEMBER = "MEMBER", _real_jupyter_format_aspect = "real_jupyter_format_aspect", _real_jupyter_lint_aspect = "real_jupyter_lint_aspect", _real_jupyter_typecheck_aspect = "real_jupyter_typecheck_aspect")
load("//core/quality:families/latex.bzl", _LATEX_MEMBER = "MEMBER", _real_latex_format_aspect = "real_latex_format_aspect", _real_latex_lint_aspect = "real_latex_lint_aspect")
load("//core/quality:families/nix.bzl", _NIX_MEMBER = "MEMBER", _real_nix_format_aspect = "real_nix_format_aspect", _real_nix_lint_aspect = "real_nix_lint_aspect")
load("//core/quality:families/oci_image.bzl", _OCI_IMAGE_MEMBER = "MEMBER", _real_oci_image_lint_aspect = "real_oci_image_lint_aspect", _real_oci_image_typecheck_aspect = "real_oci_image_typecheck_aspect")
load("//core/quality:families/pkl.bzl", _PKL_MEMBER = "MEMBER", _real_pkl_format_aspect = "real_pkl_format_aspect", _real_pkl_lint_aspect = "real_pkl_lint_aspect", _real_pkl_typecheck_aspect = "real_pkl_typecheck_aspect")
load("//core/quality:families/protobuf.bzl", _PROTOBUF_MEMBER = "MEMBER", _PROTOBUF_RECOGNIZERS = "RECOGNIZERS", _real_protobuf_format_aspect = "real_protobuf_format_aspect", _real_protobuf_lint_aspect = "real_protobuf_lint_aspect", _real_protobuf_typecheck_aspect = "real_protobuf_typecheck_aspect")
load("//core/quality:families/shell.bzl", _SHELL_MEMBER = "MEMBER", _SHELL_RECOGNIZER = "RECOGNIZER", _real_shell_format_aspect = "real_shell_format_aspect", _real_shell_lint_aspect = "real_shell_lint_aspect")
load("//core/quality:families/text.bzl", _TEXT_MEMBER = "MEMBER", _real_text_lint_aspect = "real_text_lint_aspect")
load("//core/quality:families/typst.bzl", _TYPST_MEMBER = "MEMBER", _real_typst_format_aspect = "real_typst_format_aspect", _real_typst_lint_aspect = "real_typst_lint_aspect")
load("//core/quality:families/web.bzl", _WEB_MEMBER = "MEMBER", _real_js_gplint_lint_aspect = "real_js_gplint_lint_aspect")
load("//core/quality:families/xml.bzl", _XML_MEMBER = "MEMBER", _real_xml_lint_aspect = "real_xml_lint_aspect")
load("//core/quality:families/yaml.bzl", _YAML_MEMBER = "MEMBER", _real_yaml_format_aspect = "real_yaml_format_aspect", _real_yaml_lint_aspect = "real_yaml_lint_aspect")
load("//core/quality:real_core.bzl", "real_merged_config", "real_upstream_direct_sources", _real_policy_error = "real_policy_error", _real_shard_result_stems = "real_shard_result_stems", _real_skip_notes = "real_skip_notes", _real_tool_table_error = "real_tool_table_error", _real_tool_table_shape_error = "real_tool_table_shape_error", _real_unavailable_tools = "real_unavailable_tools", _real_wired_capabilities = "real_wired_capabilities")
load("//d/private/quality:d.bzl", _D_MEMBER = "MEMBER", _real_d_lint_aspect = "real_d_lint_aspect", _real_d_typecheck_aspect = "real_d_typecheck_aspect")
load("//dart/private/quality:dart.bzl", _DART_MEMBER = "MEMBER", _real_dart_format_aspect = "real_dart_format_aspect", _real_dart_lint_aspect = "real_dart_lint_aspect", _real_dart_typecheck_aspect = "real_dart_typecheck_aspect")
load("//dockerfile/private/quality:dockerfile.bzl", _DOCKERFILE_MEMBER = "MEMBER", _real_dockerfile_lint_aspect = "real_dockerfile_lint_aspect")
load("//dotnet/private/quality:dotnet.bzl", _DOTNET_MEMBER = "MEMBER", _DOTNET_RECOGNIZER = "RECOGNIZER", _real_dotnet_format_aspect = "real_dotnet_format_aspect", _real_dotnet_lint_aspect = "real_dotnet_lint_aspect", _real_dotnet_typecheck_aspect = "real_dotnet_typecheck_aspect")
load("//erlang/private/quality:beam.bzl", _BEAM_MEMBER = "MEMBER", _real_elixir_format_aspect = "real_elixir_format_aspect", _real_elixir_lint_aspect = "real_elixir_lint_aspect", _real_erlang_format_aspect = "real_erlang_format_aspect", _real_erlang_lint_aspect = "real_erlang_lint_aspect", _real_erlang_typecheck_aspect = "real_erlang_typecheck_aspect")
load("//flatbuffers/private/quality:flatbuffers.bzl", _FLATBUFFERS_MEMBER = "MEMBER", _real_flatbuffers_lint_aspect = "real_flatbuffers_lint_aspect", _real_flatbuffers_typecheck_aspect = "real_flatbuffers_typecheck_aspect")
load("//fortran/private/quality:fortran.bzl", _FORTRAN_MEMBER = "MEMBER", _real_fortran_lint_aspect = "real_fortran_lint_aspect", _real_fortran_typecheck_aspect = "real_fortran_typecheck_aspect")
load("//go/private/quality:go.bzl", _GO_MEMBER = "MEMBER", _GO_RECOGNIZER = "RECOGNIZER", _real_go_format_aspect = "real_go_format_aspect", _real_go_lint_aspect = "real_go_lint_aspect", _real_go_typecheck_aspect = "real_go_typecheck_aspect")
load("//haskell/private/quality:haskell.bzl", _HASKELL_MEMBER = "MEMBER", _real_haskell_format_aspect = "real_haskell_format_aspect", _real_haskell_lint_aspect = "real_haskell_lint_aspect", _real_haskell_typecheck_aspect = "real_haskell_typecheck_aspect")
load("//java/private/quality:jvm.bzl", _JVM_MEMBER = "MEMBER", _JVM_RECOGNIZER = "RECOGNIZER", _real_bytecode_lint_aspect = "real_bytecode_lint_aspect", _real_jvm_format_aspect = "real_jvm_format_aspect", _real_jvm_lint_aspect = "real_jvm_lint_aspect", _real_jvm_typecheck_aspect = "real_jvm_typecheck_aspect")
load("//javascript/private/quality:js.bzl", _JS_MEMBER = "MEMBER", _JS_RECOGNIZER = "RECOGNIZER", _real_js_eslint_lint_aspect = "real_js_eslint_lint_aspect", _real_js_graphql_eslint_lint_aspect = "real_js_graphql_eslint_lint_aspect", _real_js_graphql_eslint_typecheck_aspect = "real_js_graphql_eslint_typecheck_aspect", _real_js_prettier_format_aspect = "real_js_prettier_format_aspect", _real_js_redocly_lint_aspect = "real_js_redocly_lint_aspect", _real_js_remark_format_aspect = "real_js_remark_format_aspect", _real_js_stylelint_lint_aspect = "real_js_stylelint_lint_aspect", _real_js_typecheck_aspect = "real_js_typecheck_aspect")
load("//julia/private/quality:julia.bzl", _JULIA_MEMBER = "MEMBER", _JULIA_RECOGNIZER = "RECOGNIZER", _real_julia_format_aspect = "real_julia_format_aspect", _real_julia_lint_aspect = "real_julia_lint_aspect", _real_julia_typecheck_aspect = "real_julia_typecheck_aspect")
load("//kotlin/private/quality:kotlin.bzl", _KOTLIN_MEMBER = "MEMBER", _real_kotlin_format_aspect = "real_kotlin_format_aspect", _real_kotlin_lint_aspect = "real_kotlin_lint_aspect", _real_kotlin_typecheck_aspect = "real_kotlin_typecheck_aspect")
load("//kubernetes/private/quality:kubernetes.bzl", _KUBERNETES_MEMBER = "MEMBER", _real_kubernetes_lint_aspect = "real_kubernetes_lint_aspect")
load("//lua/private/quality:lua.bzl", _LUA_MEMBER = "MEMBER", _real_lua_format_aspect = "real_lua_format_aspect", _real_lua_lint_aspect = "real_lua_lint_aspect", _real_lua_typecheck_aspect = "real_lua_typecheck_aspect")
load("//make/private/quality:make.bzl", _MAKE_MEMBER = "MEMBER", _real_make_format_aspect = "real_make_format_aspect", _real_make_lint_aspect = "real_make_lint_aspect")
load("//ocaml/private/quality:ocaml.bzl", _OCAML_MEMBER = "MEMBER", _real_ocaml_format_aspect = "real_ocaml_format_aspect", _real_ocaml_lint_aspect = "real_ocaml_lint_aspect", _real_ocaml_typecheck_aspect = "real_ocaml_typecheck_aspect")
load("//perl/private/quality:perl.bzl", _PERL_MEMBER = "MEMBER", _PERL_RECOGNIZER = "RECOGNIZER", _real_perl_format_aspect = "real_perl_format_aspect", _real_perl_lint_aspect = "real_perl_lint_aspect", _real_perl_typecheck_aspect = "real_perl_typecheck_aspect")
load("//php/private/quality:php.bzl", _PHP_MEMBER = "MEMBER", _real_php_lint_aspect = "real_php_lint_aspect", _real_php_typecheck_aspect = "real_php_typecheck_aspect")
load("//powershell/private/quality:powershell.bzl", _POWERSHELL_MEMBER = "MEMBER", _real_powershell_format_aspect = "real_powershell_format_aspect", _real_powershell_lint_aspect = "real_powershell_lint_aspect")
load("//python/private/quality:python.bzl", _PYTHON_MEMBER = "MEMBER", _PYTHON_RECOGNIZER = "RECOGNIZER", _real_python_format_aspect = "real_python_format_aspect", _real_python_lint_aspect = "real_python_lint_aspect", _real_python_typecheck_aspect = "real_python_typecheck_aspect")
load("//rego/private/quality:rego.bzl", _REGO_MEMBER = "MEMBER", _real_rego_format_aspect = "real_rego_format_aspect", _real_rego_lint_aspect = "real_rego_lint_aspect", _real_rego_typecheck_aspect = "real_rego_typecheck_aspect")
load("//ruby/private/quality:ruby.bzl", _RUBY_MEMBER = "MEMBER", _real_ruby_format_aspect = "real_ruby_format_aspect", _real_ruby_lint_aspect = "real_ruby_lint_aspect", _real_ruby_typecheck_aspect = "real_ruby_typecheck_aspect")
load("//rust/private/quality:rust.bzl", _RUST_HARNESS_SOURCES = "harness_sources", _RUST_MEMBER = "MEMBER", _RUST_RECOGNIZER = "RECOGNIZER", _RUST_TOOLCHAIN = "TOOLCHAIN", _merge_inherited_sources = "merge_inherited_sources", _real_rust_format_aspect = "real_rust_format_aspect", _real_rust_lint_aspect = "real_rust_lint_aspect", _real_rust_typecheck_aspect = "real_rust_typecheck_aspect")
load("//scala/private/quality:scala.bzl", _SCALA_MEMBER = "MEMBER", _real_scala_format_aspect = "real_scala_format_aspect", _real_scala_lint_aspect = "real_scala_lint_aspect", _real_scala_typecheck_aspect = "real_scala_typecheck_aspect")
load("//sql/private/quality:sql.bzl", _SQL_MEMBER = "MEMBER", _real_sql_format_aspect = "real_sql_format_aspect", _real_sql_lint_aspect = "real_sql_lint_aspect")
load("//swift/private/quality:swift.bzl", _SWIFT_MEMBER = "MEMBER", _SWIFT_RECOGNIZER = "RECOGNIZER", _real_swift_format_aspect = "real_swift_format_aspect", _real_swift_lint_aspect = "real_swift_lint_aspect", _real_swift_typecheck_aspect = "real_swift_typecheck_aspect")
load("//terraform/private/quality:terraform.bzl", _TERRAFORM_MEMBER = "MEMBER", _real_terraform_format_aspect = "real_terraform_format_aspect", _real_terraform_lint_aspect = "real_terraform_lint_aspect", _real_terraform_typecheck_aspect = "real_terraform_typecheck_aspect")
load("//thrift/private/quality:thrift.bzl", _THRIFT_MEMBER = "MEMBER", _real_thrift_lint_aspect = "real_thrift_lint_aspect", _real_thrift_typecheck_aspect = "real_thrift_typecheck_aspect")
load("//tools/docs:aspect.bzl", _real_docs_aspect = "real_docs_aspect")
load("//tools/docs/avro:aspect.bzl", _real_avro_docs_aspect = "real_avro_docs_aspect")
load("//tools/docs/beam:aspect.bzl", _real_beam_docs_aspect = "real_beam_docs_aspect")
load("//tools/docs/cc:aspect.bzl", _real_cc_docs_aspect = "real_cc_docs_aspect")
load("//tools/docs/components:aspect.bzl", _real_components_docs_aspect = "real_components_docs_aspect")
load("//tools/docs/d:aspect.bzl", _real_d_docs_aspect = "real_d_docs_aspect")
load("//tools/docs/dart:aspect.bzl", _real_dart_docs_aspect = "real_dart_docs_aspect")
load("//tools/docs/dotnet:aspect.bzl", _real_dotnet_docs_aspect = "real_dotnet_docs_aspect")
load("//tools/docs/fortran:aspect.bzl", _real_fortran_docs_aspect = "real_fortran_docs_aspect")
load("//tools/docs/go:aspect.bzl", _real_go_docs_aspect = "real_go_docs_aspect")
load("//tools/docs/haskell:aspect.bzl", _real_haskell_docs_aspect = "real_haskell_docs_aspect")
load("//tools/docs/javascript:aspect.bzl", _real_javascript_docs_aspect = "real_javascript_docs_aspect")
load("//tools/docs/julia:aspect.bzl", _real_julia_docs_aspect = "real_julia_docs_aspect")
load("//tools/docs/jvm:aspect.bzl", _real_jvm_docs_aspect = "real_jvm_docs_aspect")
load("//tools/docs/kotlin:aspect.bzl", _real_kotlin_docs_aspect = "real_kotlin_docs_aspect")
load("//tools/docs/lua:aspect.bzl", _real_lua_docs_aspect = "real_lua_docs_aspect")
load("//tools/docs/ocaml:aspect.bzl", _real_ocaml_docs_aspect = "real_ocaml_docs_aspect")
load("//tools/docs/perl:aspect.bzl", _real_perl_docs_aspect = "real_perl_docs_aspect")
load("//tools/docs/php:aspect.bzl", _real_php_docs_aspect = "real_php_docs_aspect")
load("//tools/docs/powershell:aspect.bzl", _real_powershell_docs_aspect = "real_powershell_docs_aspect")
load("//tools/docs/protobuf:aspect.bzl", _real_protobuf_docs_aspect = "real_protobuf_docs_aspect")
load("//tools/docs/python:aspect.bzl", _real_python_docs_aspect = "real_python_docs_aspect")
load("//tools/docs/ruby:aspect.bzl", _real_ruby_docs_aspect = "real_ruby_docs_aspect")
load("//tools/docs/rust:aspect.bzl", _real_rust_docs_aspect = "real_rust_docs_aspect")
load("//tools/docs/scala:aspect.bzl", _real_scala_docs_aspect = "real_scala_docs_aspect")
load("//tools/docs/schema:aspect.bzl", _real_api_spec_docs_aspect = "real_api_spec_docs_aspect", _real_capnproto_docs_aspect = "real_capnproto_docs_aspect", _real_flatbuffers_docs_aspect = "real_flatbuffers_docs_aspect", _real_thrift_docs_aspect = "real_thrift_docs_aspect")
load("//tools/docs/swift:aspect.bzl", _real_swift_docs_aspect = "real_swift_docs_aspect")
load("//tools/docs/typescript:aspect.bzl", _real_typescript_docs_aspect = "real_typescript_docs_aspect")
load("//tools/docs/zig:aspect.bzl", _real_zig_docs_aspect = "real_zig_docs_aspect")
load("//zig/private/quality:zig.bzl", _ZIG_MEMBER = "MEMBER", _real_zig_format_aspect = "real_zig_format_aspect", _real_zig_lint_aspect = "real_zig_lint_aspect", _real_zig_typecheck_aspect = "real_zig_typecheck_aspect")
# END GENERATED LANG ASPECT LOADS

visibility(["//core/..."])

# BEGIN GENERATED DOCS ASPECT EXPORTS
real_avro_docs_aspect = _real_avro_docs_aspect

real_beam_docs_aspect = _real_beam_docs_aspect

real_cc_docs_aspect = _real_cc_docs_aspect

real_components_docs_aspect = _real_components_docs_aspect

real_d_docs_aspect = _real_d_docs_aspect

real_dart_docs_aspect = _real_dart_docs_aspect

real_dotnet_docs_aspect = _real_dotnet_docs_aspect

real_fortran_docs_aspect = _real_fortran_docs_aspect

real_go_docs_aspect = _real_go_docs_aspect

real_haskell_docs_aspect = _real_haskell_docs_aspect

real_javascript_docs_aspect = _real_javascript_docs_aspect

real_julia_docs_aspect = _real_julia_docs_aspect

real_jvm_docs_aspect = _real_jvm_docs_aspect

real_kotlin_docs_aspect = _real_kotlin_docs_aspect

real_lua_docs_aspect = _real_lua_docs_aspect

real_ocaml_docs_aspect = _real_ocaml_docs_aspect

real_perl_docs_aspect = _real_perl_docs_aspect

real_php_docs_aspect = _real_php_docs_aspect

real_powershell_docs_aspect = _real_powershell_docs_aspect

real_protobuf_docs_aspect = _real_protobuf_docs_aspect

real_python_docs_aspect = _real_python_docs_aspect

real_ruby_docs_aspect = _real_ruby_docs_aspect

real_rust_docs_aspect = _real_rust_docs_aspect

real_scala_docs_aspect = _real_scala_docs_aspect

real_api_spec_docs_aspect = _real_api_spec_docs_aspect

real_capnproto_docs_aspect = _real_capnproto_docs_aspect

real_flatbuffers_docs_aspect = _real_flatbuffers_docs_aspect

real_thrift_docs_aspect = _real_thrift_docs_aspect

real_swift_docs_aspect = _real_swift_docs_aspect

real_typescript_docs_aspect = _real_typescript_docs_aspect

real_zig_docs_aspect = _real_zig_docs_aspect

real_docs_aspect = _real_docs_aspect
# END GENERATED DOCS ASPECT EXPORTS

real_ansible_format_aspect = _real_ansible_format_aspect

real_ansible_lint_aspect = _real_ansible_lint_aspect

real_avro_lint_aspect = _real_avro_lint_aspect

real_avro_typecheck_aspect = _real_avro_typecheck_aspect

real_bicep_format_aspect = _real_bicep_format_aspect

real_bicep_lint_aspect = _real_bicep_lint_aspect

real_capnp_lint_aspect = _real_capnp_lint_aspect

real_capnp_typecheck_aspect = _real_capnp_typecheck_aspect

real_cc_format_aspect = _real_cc_format_aspect

real_cc_lint_aspect = _real_cc_lint_aspect

real_cc_typecheck_aspect = _real_cc_typecheck_aspect

real_cloudformation_lint_aspect = _real_cloudformation_lint_aspect

real_cmake_format_aspect = _real_cmake_format_aspect

real_cmake_lint_aspect = _real_cmake_lint_aspect

real_asciidoctor_lint_aspect = _real_asciidoctor_lint_aspect

real_biome_format_aspect = _real_biome_format_aspect

real_biome_lint_aspect = _real_biome_lint_aspect

real_docstrfmt_format_aspect = _real_docstrfmt_format_aspect

real_format_aspect = _real_format_aspect

real_lint_aspect = _real_lint_aspect

real_typecheck_aspect = _real_typecheck_aspect

real_vale_lint_aspect = _real_vale_lint_aspect

real_cue_format_aspect = _real_cue_format_aspect

real_cue_typecheck_aspect = _real_cue_typecheck_aspect

real_go_module_format_aspect = _real_go_module_format_aspect

real_html_template_format_aspect = _real_html_template_format_aspect

real_html_template_lint_aspect = _real_html_template_lint_aspect

real_jsonnet_format_aspect = _real_jsonnet_format_aspect

real_jsonnet_lint_aspect = _real_jsonnet_lint_aspect

real_jupyter_format_aspect = _real_jupyter_format_aspect

real_jupyter_lint_aspect = _real_jupyter_lint_aspect

real_jupyter_typecheck_aspect = _real_jupyter_typecheck_aspect

real_latex_format_aspect = _real_latex_format_aspect

real_latex_lint_aspect = _real_latex_lint_aspect

real_nix_format_aspect = _real_nix_format_aspect

real_nix_lint_aspect = _real_nix_lint_aspect

real_oci_image_lint_aspect = _real_oci_image_lint_aspect

real_oci_image_typecheck_aspect = _real_oci_image_typecheck_aspect

real_pkl_format_aspect = _real_pkl_format_aspect

real_pkl_lint_aspect = _real_pkl_lint_aspect

real_pkl_typecheck_aspect = _real_pkl_typecheck_aspect

real_protobuf_format_aspect = _real_protobuf_format_aspect

real_protobuf_lint_aspect = _real_protobuf_lint_aspect

real_protobuf_typecheck_aspect = _real_protobuf_typecheck_aspect

real_shell_format_aspect = _real_shell_format_aspect

real_shell_lint_aspect = _real_shell_lint_aspect

real_text_lint_aspect = _real_text_lint_aspect

real_typst_format_aspect = _real_typst_format_aspect

real_typst_lint_aspect = _real_typst_lint_aspect

real_js_gplint_lint_aspect = _real_js_gplint_lint_aspect

real_xml_lint_aspect = _real_xml_lint_aspect

real_yaml_format_aspect = _real_yaml_format_aspect

real_yaml_lint_aspect = _real_yaml_lint_aspect

real_d_lint_aspect = _real_d_lint_aspect

real_d_typecheck_aspect = _real_d_typecheck_aspect

real_dart_format_aspect = _real_dart_format_aspect

real_dart_lint_aspect = _real_dart_lint_aspect

real_dart_typecheck_aspect = _real_dart_typecheck_aspect

real_dockerfile_lint_aspect = _real_dockerfile_lint_aspect

real_dotnet_format_aspect = _real_dotnet_format_aspect

real_dotnet_lint_aspect = _real_dotnet_lint_aspect

real_dotnet_typecheck_aspect = _real_dotnet_typecheck_aspect

real_elixir_format_aspect = _real_elixir_format_aspect

real_elixir_lint_aspect = _real_elixir_lint_aspect

real_erlang_format_aspect = _real_erlang_format_aspect

real_erlang_lint_aspect = _real_erlang_lint_aspect

real_erlang_typecheck_aspect = _real_erlang_typecheck_aspect

real_flatbuffers_lint_aspect = _real_flatbuffers_lint_aspect

real_flatbuffers_typecheck_aspect = _real_flatbuffers_typecheck_aspect

real_fortran_lint_aspect = _real_fortran_lint_aspect

real_fortran_typecheck_aspect = _real_fortran_typecheck_aspect

real_go_format_aspect = _real_go_format_aspect

real_go_lint_aspect = _real_go_lint_aspect

real_go_typecheck_aspect = _real_go_typecheck_aspect

real_haskell_format_aspect = _real_haskell_format_aspect

real_haskell_lint_aspect = _real_haskell_lint_aspect

real_haskell_typecheck_aspect = _real_haskell_typecheck_aspect

real_jvm_format_aspect = _real_jvm_format_aspect

real_jvm_lint_aspect = _real_jvm_lint_aspect
real_bytecode_lint_aspect = _real_bytecode_lint_aspect

real_jvm_typecheck_aspect = _real_jvm_typecheck_aspect

real_js_eslint_lint_aspect = _real_js_eslint_lint_aspect

real_js_graphql_eslint_lint_aspect = _real_js_graphql_eslint_lint_aspect

real_js_graphql_eslint_typecheck_aspect = _real_js_graphql_eslint_typecheck_aspect

real_js_prettier_format_aspect = _real_js_prettier_format_aspect

real_js_redocly_lint_aspect = _real_js_redocly_lint_aspect

real_js_remark_format_aspect = _real_js_remark_format_aspect

real_js_stylelint_lint_aspect = _real_js_stylelint_lint_aspect

real_js_typecheck_aspect = _real_js_typecheck_aspect

real_julia_format_aspect = _real_julia_format_aspect

real_julia_lint_aspect = _real_julia_lint_aspect

real_julia_typecheck_aspect = _real_julia_typecheck_aspect

real_kotlin_format_aspect = _real_kotlin_format_aspect

real_kotlin_lint_aspect = _real_kotlin_lint_aspect

real_kotlin_typecheck_aspect = _real_kotlin_typecheck_aspect

real_kubernetes_lint_aspect = _real_kubernetes_lint_aspect

real_lua_format_aspect = _real_lua_format_aspect

real_lua_lint_aspect = _real_lua_lint_aspect

real_lua_typecheck_aspect = _real_lua_typecheck_aspect

real_make_format_aspect = _real_make_format_aspect

real_make_lint_aspect = _real_make_lint_aspect

real_ocaml_format_aspect = _real_ocaml_format_aspect

real_ocaml_lint_aspect = _real_ocaml_lint_aspect

real_ocaml_typecheck_aspect = _real_ocaml_typecheck_aspect

real_perl_format_aspect = _real_perl_format_aspect

real_perl_lint_aspect = _real_perl_lint_aspect
real_perl_typecheck_aspect = _real_perl_typecheck_aspect

real_php_lint_aspect = _real_php_lint_aspect

real_php_typecheck_aspect = _real_php_typecheck_aspect

real_powershell_format_aspect = _real_powershell_format_aspect

real_powershell_lint_aspect = _real_powershell_lint_aspect

real_python_format_aspect = _real_python_format_aspect

real_python_lint_aspect = _real_python_lint_aspect

real_python_typecheck_aspect = _real_python_typecheck_aspect

real_rego_format_aspect = _real_rego_format_aspect

real_rego_lint_aspect = _real_rego_lint_aspect

real_rego_typecheck_aspect = _real_rego_typecheck_aspect

real_ruby_format_aspect = _real_ruby_format_aspect

real_ruby_lint_aspect = _real_ruby_lint_aspect

real_ruby_typecheck_aspect = _real_ruby_typecheck_aspect

real_rust_format_aspect = _real_rust_format_aspect

real_rust_lint_aspect = _real_rust_lint_aspect

real_rust_typecheck_aspect = _real_rust_typecheck_aspect

real_scala_format_aspect = _real_scala_format_aspect

real_scala_lint_aspect = _real_scala_lint_aspect

real_scala_typecheck_aspect = _real_scala_typecheck_aspect

real_sql_format_aspect = _real_sql_format_aspect

real_sql_lint_aspect = _real_sql_lint_aspect

real_swift_format_aspect = _real_swift_format_aspect

real_swift_lint_aspect = _real_swift_lint_aspect

real_swift_typecheck_aspect = _real_swift_typecheck_aspect

real_terraform_format_aspect = _real_terraform_format_aspect

real_terraform_lint_aspect = _real_terraform_lint_aspect

real_terraform_typecheck_aspect = _real_terraform_typecheck_aspect

real_thrift_lint_aspect = _real_thrift_lint_aspect

real_thrift_typecheck_aspect = _real_thrift_typecheck_aspect

real_zig_format_aspect = _real_zig_format_aspect

real_zig_lint_aspect = _real_zig_lint_aspect

real_zig_typecheck_aspect = _real_zig_typecheck_aspect

# BEGIN GENERATED FAMILY TABLES
FAMILY_MEMBERS = {
    "@rules_dx//ansible/private/quality:ansible.bzl": _ANSIBLE_MEMBER,
    "@rules_dx//avro/private/quality:avro.bzl": _AVRO_MEMBER,
    "@rules_dx//bicep/private/quality:bicep.bzl": _BICEP_MEMBER,
    "@rules_dx//capnproto/private/quality:capnproto.bzl": _CAPNPROTO_MEMBER,
    "@rules_dx//cc/private/quality:cc.bzl": _CC_MEMBER,
    "@rules_dx//cloudformation/private/quality:cloudformation.bzl": _CLOUDFORMATION_MEMBER,
    "@rules_dx//cmake/private/quality:cmake.bzl": _CMAKE_MEMBER,
    "@rules_dx//core/quality:families/core.bzl": _CORE_MEMBER,
    "@rules_dx//core/quality:families/cue.bzl": _CUE_MEMBER,
    "@rules_dx//core/quality:families/go_module.bzl": _GO_MODULE_MEMBER,
    "@rules_dx//core/quality:families/html_template.bzl": _HTML_TEMPLATE_MEMBER,
    "@rules_dx//core/quality:families/jsonnet.bzl": _JSONNET_MEMBER,
    "@rules_dx//core/quality:families/jupyter.bzl": _JUPYTER_MEMBER,
    "@rules_dx//core/quality:families/latex.bzl": _LATEX_MEMBER,
    "@rules_dx//core/quality:families/nix.bzl": _NIX_MEMBER,
    "@rules_dx//core/quality:families/oci_image.bzl": _OCI_IMAGE_MEMBER,
    "@rules_dx//core/quality:families/pkl.bzl": _PKL_MEMBER,
    "@rules_dx//core/quality:families/protobuf.bzl": _PROTOBUF_MEMBER,
    "@rules_dx//core/quality:families/shell.bzl": _SHELL_MEMBER,
    "@rules_dx//core/quality:families/text.bzl": _TEXT_MEMBER,
    "@rules_dx//core/quality:families/typst.bzl": _TYPST_MEMBER,
    "@rules_dx//core/quality:families/web.bzl": _WEB_MEMBER,
    "@rules_dx//core/quality:families/xml.bzl": _XML_MEMBER,
    "@rules_dx//core/quality:families/yaml.bzl": _YAML_MEMBER,
    "@rules_dx//d/private/quality:d.bzl": _D_MEMBER,
    "@rules_dx//dart/private/quality:dart.bzl": _DART_MEMBER,
    "@rules_dx//dockerfile/private/quality:dockerfile.bzl": _DOCKERFILE_MEMBER,
    "@rules_dx//dotnet/private/quality:dotnet.bzl": _DOTNET_MEMBER,
    "@rules_dx//erlang/private/quality:beam.bzl": _BEAM_MEMBER,
    "@rules_dx//flatbuffers/private/quality:flatbuffers.bzl": _FLATBUFFERS_MEMBER,
    "@rules_dx//fortran/private/quality:fortran.bzl": _FORTRAN_MEMBER,
    "@rules_dx//go/private/quality:go.bzl": _GO_MEMBER,
    "@rules_dx//haskell/private/quality:haskell.bzl": _HASKELL_MEMBER,
    "@rules_dx//java/private/quality:jvm.bzl": _JVM_MEMBER,
    "@rules_dx//javascript/private/quality:js.bzl": _JS_MEMBER,
    "@rules_dx//julia/private/quality:julia.bzl": _JULIA_MEMBER,
    "@rules_dx//kotlin/private/quality:kotlin.bzl": _KOTLIN_MEMBER,
    "@rules_dx//kubernetes/private/quality:kubernetes.bzl": _KUBERNETES_MEMBER,
    "@rules_dx//lua/private/quality:lua.bzl": _LUA_MEMBER,
    "@rules_dx//make/private/quality:make.bzl": _MAKE_MEMBER,
    "@rules_dx//ocaml/private/quality:ocaml.bzl": _OCAML_MEMBER,
    "@rules_dx//perl/private/quality:perl.bzl": _PERL_MEMBER,
    "@rules_dx//php/private/quality:php.bzl": _PHP_MEMBER,
    "@rules_dx//powershell/private/quality:powershell.bzl": _POWERSHELL_MEMBER,
    "@rules_dx//python/private/quality:python.bzl": _PYTHON_MEMBER,
    "@rules_dx//rego/private/quality:rego.bzl": _REGO_MEMBER,
    "@rules_dx//ruby/private/quality:ruby.bzl": _RUBY_MEMBER,
    "@rules_dx//rust/private/quality:rust.bzl": _RUST_MEMBER,
    "@rules_dx//scala/private/quality:scala.bzl": _SCALA_MEMBER,
    "@rules_dx//sql/private/quality:sql.bzl": _SQL_MEMBER,
    "@rules_dx//swift/private/quality:swift.bzl": _SWIFT_MEMBER,
    "@rules_dx//terraform/private/quality:terraform.bzl": _TERRAFORM_MEMBER,
    "@rules_dx//thrift/private/quality:thrift.bzl": _THRIFT_MEMBER,
    "@rules_dx//zig/private/quality:zig.bzl": _ZIG_MEMBER,
}
# END GENERATED FAMILY TABLES

_CFG = real_merged_config(
    [member.cfg for member in FAMILY_MEMBERS.values()],
    source_recognizers = _PROTOBUF_RECOGNIZERS + [_RUST_RECOGNIZER, _CC_RECOGNIZER, _GO_RECOGNIZER, _JVM_RECOGNIZER, _PYTHON_RECOGNIZER, _SHELL_RECOGNIZER, _DOTNET_RECOGNIZER, _JS_RECOGNIZER, _JULIA_RECOGNIZER, _PERL_RECOGNIZER, _SWIFT_RECOGNIZER],
    harness_sources = _RUST_HARNESS_SOURCES,
    toolchain = _RUST_TOOLCHAIN,
    check_policy = True,
)

_RUST_COMPILE_TOOLS = ["clippy", "rustc"]

merge_inherited_sources = _merge_inherited_sources

def real_policy_error(policy, capability, what):
    """Validates the selected workspace policy for one real capability."""
    return _real_policy_error(_CFG, policy, capability, what)

def upstream_direct_sources(target, ctx):
    """Derives directly owned sources for an ordinary upstream native target."""
    return real_upstream_direct_sources(_CFG.source_recognizers, target, ctx)

def real_tool_table_error():
    """Validates the real tool table and that a built shard runs every tool capability."""
    return _real_tool_table_error(_CFG)

def real_shard_result_stems():
    """Maps each shard's dx_results stem ("real-" + capability + suffix) to its shard name."""
    return _real_shard_result_stems(_CFG)

def real_wired_capabilities():
    """Maps each tool to the sorted capabilities a built shard aspect runs for it."""
    return _real_wired_capabilities(_CFG)

def real_captured_tools():
    """Returns the tools whose output a quality action captures. Clippy and rustc report through the compile that Bazel already runs."""
    return sorted([tool for tool, spec in _CFG.tools.items() if spec["kind"] != "upstream" and tool not in _RUST_COMPILE_TOOLS])

real_tool_table_shape_error = _real_tool_table_shape_error
real_skip_notes = _real_skip_notes
real_unavailable_tools = _real_unavailable_tools

real_docs_aspects = [
    real_docs_aspect,
    real_api_spec_docs_aspect,
    real_avro_docs_aspect,
    real_capnproto_docs_aspect,
    real_cc_docs_aspect,
    real_components_docs_aspect,
    real_d_docs_aspect,
    real_dart_docs_aspect,
    real_dotnet_docs_aspect,
    real_flatbuffers_docs_aspect,
    real_fortran_docs_aspect,
    real_go_docs_aspect,
    real_haskell_docs_aspect,
    real_javascript_docs_aspect,
    real_julia_docs_aspect,
    real_beam_docs_aspect,
    real_jvm_docs_aspect,
    real_kotlin_docs_aspect,
    real_scala_docs_aspect,
    real_lua_docs_aspect,
    real_ocaml_docs_aspect,
    real_perl_docs_aspect,
    real_php_docs_aspect,
    real_powershell_docs_aspect,
    real_protobuf_docs_aspect,
    real_python_docs_aspect,
    real_ruby_docs_aspect,
    real_rust_docs_aspect,
    real_swift_docs_aspect,
    real_thrift_docs_aspect,
    real_typescript_docs_aspect,
    real_zig_docs_aspect,
]

SHARD_ASPECTS = {
    "real_ansible_format": _real_ansible_format_aspect,
    "real_ansible_lint": _real_ansible_lint_aspect,
    "real_asciidoctor_lint": _real_asciidoctor_lint_aspect,
    "real_avro_lint": _real_avro_lint_aspect,
    "real_avro_typecheck": _real_avro_typecheck_aspect,
    "real_bicep_format": _real_bicep_format_aspect,
    "real_bicep_lint": _real_bicep_lint_aspect,
    "real_biome_format": _real_biome_format_aspect,
    "real_biome_lint": _real_biome_lint_aspect,
    "real_capnp_lint": _real_capnp_lint_aspect,
    "real_capnp_typecheck": _real_capnp_typecheck_aspect,
    "real_cc_format": _real_cc_format_aspect,
    "real_cc_lint": _real_cc_lint_aspect,
    "real_cc_typecheck": _real_cc_typecheck_aspect,
    "real_cloudformation_lint": _real_cloudformation_lint_aspect,
    "real_cmake_format": _real_cmake_format_aspect,
    "real_cmake_lint": _real_cmake_lint_aspect,
    "real_cue_format": _real_cue_format_aspect,
    "real_cue_typecheck": _real_cue_typecheck_aspect,
    "real_d_lint": _real_d_lint_aspect,
    "real_d_typecheck": _real_d_typecheck_aspect,
    "real_dart_format": _real_dart_format_aspect,
    "real_dart_lint": _real_dart_lint_aspect,
    "real_dart_typecheck": _real_dart_typecheck_aspect,
    "real_dockerfile_lint": _real_dockerfile_lint_aspect,
    "real_docstrfmt_format": _real_docstrfmt_format_aspect,
    "real_dotnet_format": _real_dotnet_format_aspect,
    "real_dotnet_lint": _real_dotnet_lint_aspect,
    "real_dotnet_typecheck": _real_dotnet_typecheck_aspect,
    "real_elixir_format": _real_elixir_format_aspect,
    "real_elixir_lint": _real_elixir_lint_aspect,
    "real_erlang_format": _real_erlang_format_aspect,
    "real_erlang_lint": _real_erlang_lint_aspect,
    "real_erlang_typecheck": _real_erlang_typecheck_aspect,
    "real_flatbuffers_lint": _real_flatbuffers_lint_aspect,
    "real_flatbuffers_typecheck": _real_flatbuffers_typecheck_aspect,
    "real_format": _real_format_aspect,
    "real_fortran_lint": _real_fortran_lint_aspect,
    "real_fortran_typecheck": _real_fortran_typecheck_aspect,
    "real_go_format": _real_go_format_aspect,
    "real_go_lint": _real_go_lint_aspect,
    "real_go_module_format": _real_go_module_format_aspect,
    "real_go_typecheck": _real_go_typecheck_aspect,
    "real_haskell_format": _real_haskell_format_aspect,
    "real_haskell_lint": _real_haskell_lint_aspect,
    "real_haskell_typecheck": _real_haskell_typecheck_aspect,
    "real_html_template_format": _real_html_template_format_aspect,
    "real_html_template_lint": _real_html_template_lint_aspect,
    "real_js_eslint_lint": _real_js_eslint_lint_aspect,
    "real_js_gplint_lint": _real_js_gplint_lint_aspect,
    "real_js_graphql_eslint_lint": _real_js_graphql_eslint_lint_aspect,
    "real_js_graphql_eslint_typecheck": _real_js_graphql_eslint_typecheck_aspect,
    "real_js_prettier_format": _real_js_prettier_format_aspect,
    "real_js_redocly_lint": _real_js_redocly_lint_aspect,
    "real_js_remark_format": _real_js_remark_format_aspect,
    "real_js_stylelint_lint": _real_js_stylelint_lint_aspect,
    "real_js_typecheck": _real_js_typecheck_aspect,
    "real_jsonnet_format": _real_jsonnet_format_aspect,
    "real_jsonnet_lint": _real_jsonnet_lint_aspect,
    "real_julia_format": _real_julia_format_aspect,
    "real_julia_lint": _real_julia_lint_aspect,
    "real_julia_typecheck": _real_julia_typecheck_aspect,
    "real_jupyter_format": _real_jupyter_format_aspect,
    "real_jupyter_lint": _real_jupyter_lint_aspect,
    "real_jupyter_typecheck": _real_jupyter_typecheck_aspect,
    "real_bytecode_lint": _real_bytecode_lint_aspect,
    "real_jvm_format": _real_jvm_format_aspect,
    "real_jvm_lint": _real_jvm_lint_aspect,
    "real_jvm_typecheck": _real_jvm_typecheck_aspect,
    "real_kotlin_format": _real_kotlin_format_aspect,
    "real_kotlin_lint": _real_kotlin_lint_aspect,
    "real_kotlin_typecheck": _real_kotlin_typecheck_aspect,
    "real_kubernetes_lint": _real_kubernetes_lint_aspect,
    "real_latex_format": _real_latex_format_aspect,
    "real_latex_lint": _real_latex_lint_aspect,
    "real_lint": _real_lint_aspect,
    "real_lua_format": _real_lua_format_aspect,
    "real_lua_lint": _real_lua_lint_aspect,
    "real_lua_typecheck": _real_lua_typecheck_aspect,
    "real_make_format": _real_make_format_aspect,
    "real_make_lint": _real_make_lint_aspect,
    "real_nix_format": _real_nix_format_aspect,
    "real_nix_lint": _real_nix_lint_aspect,
    "real_ocaml_format": _real_ocaml_format_aspect,
    "real_ocaml_lint": _real_ocaml_lint_aspect,
    "real_ocaml_typecheck": _real_ocaml_typecheck_aspect,
    "real_oci_image_lint": _real_oci_image_lint_aspect,
    "real_oci_image_typecheck": _real_oci_image_typecheck_aspect,
    "real_perl_format": _real_perl_format_aspect,
    "real_perl_lint": _real_perl_lint_aspect,
    "real_perl_typecheck": _real_perl_typecheck_aspect,
    "real_php_lint": _real_php_lint_aspect,
    "real_php_typecheck": _real_php_typecheck_aspect,
    "real_pkl_format": _real_pkl_format_aspect,
    "real_pkl_lint": _real_pkl_lint_aspect,
    "real_pkl_typecheck": _real_pkl_typecheck_aspect,
    "real_powershell_format": _real_powershell_format_aspect,
    "real_powershell_lint": _real_powershell_lint_aspect,
    "real_protobuf_format": _real_protobuf_format_aspect,
    "real_protobuf_lint": _real_protobuf_lint_aspect,
    "real_protobuf_typecheck": _real_protobuf_typecheck_aspect,
    "real_python_format": _real_python_format_aspect,
    "real_python_lint": _real_python_lint_aspect,
    "real_python_typecheck": _real_python_typecheck_aspect,
    "real_rego_format": _real_rego_format_aspect,
    "real_rego_lint": _real_rego_lint_aspect,
    "real_rego_typecheck": _real_rego_typecheck_aspect,
    "real_ruby_format": _real_ruby_format_aspect,
    "real_ruby_lint": _real_ruby_lint_aspect,
    "real_ruby_typecheck": _real_ruby_typecheck_aspect,
    "real_rust_format": _real_rust_format_aspect,
    "real_rust_lint": _real_rust_lint_aspect,
    "real_rust_typecheck": _real_rust_typecheck_aspect,
    "real_scala_format": _real_scala_format_aspect,
    "real_scala_lint": _real_scala_lint_aspect,
    "real_scala_typecheck": _real_scala_typecheck_aspect,
    "real_shell_format": _real_shell_format_aspect,
    "real_shell_lint": _real_shell_lint_aspect,
    "real_sql_format": _real_sql_format_aspect,
    "real_sql_lint": _real_sql_lint_aspect,
    "real_swift_format": _real_swift_format_aspect,
    "real_swift_lint": _real_swift_lint_aspect,
    "real_swift_typecheck": _real_swift_typecheck_aspect,
    "real_terraform_format": _real_terraform_format_aspect,
    "real_terraform_lint": _real_terraform_lint_aspect,
    "real_terraform_typecheck": _real_terraform_typecheck_aspect,
    "real_text_lint": _real_text_lint_aspect,
    "real_thrift_lint": _real_thrift_lint_aspect,
    "real_thrift_typecheck": _real_thrift_typecheck_aspect,
    "real_typecheck": _real_typecheck_aspect,
    "real_typst_format": _real_typst_format_aspect,
    "real_typst_lint": _real_typst_lint_aspect,
    "real_vale_lint": _real_vale_lint_aspect,
    "real_xml_lint": _real_xml_lint_aspect,
    "real_yaml_format": _real_yaml_format_aspect,
    "real_yaml_lint": _real_yaml_lint_aspect,
    "real_zig_format": _real_zig_format_aspect,
    "real_zig_lint": _real_zig_lint_aspect,
    "real_zig_typecheck": _real_zig_typecheck_aspect,
}

REAL_ASPECTS_BY_RESULT = {
    stem.removeprefix("real-"): SHARD_ASPECTS[shard]
    for stem, shard in real_shard_result_stems().items()
}
