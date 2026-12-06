"""Analysis subject observing real-aspect dx_results."""

load("//android/private/quality:android_sdk.bzl", "android_sdk_aspect")
load("//core:canonical.bzl", "strip_canonical")
load("//core/private/testing:providers.bzl", "DxSubjectInfo")
load("//core/quality:sources.bzl", "QualitySourcesInfo")
load(
    "//core/quality/testdata:all_languages.bzl",
    "real_ansible_lint_aspect",
    "real_avro_lint_aspect",
    "real_avro_typecheck_aspect",
    "real_bicep_format_aspect",
    "real_bicep_lint_aspect",
    "real_biome_format_aspect",
    "real_biome_lint_aspect",
    "real_capnp_lint_aspect",
    "real_capnp_typecheck_aspect",
    "real_cc_format_aspect",
    "real_cc_lint_aspect",
    "real_cc_typecheck_aspect",
    "real_cloudformation_lint_aspect",
    "real_cmake_format_aspect",
    "real_cmake_lint_aspect",
    "real_cue_format_aspect",
    "real_cue_typecheck_aspect",
    "real_d_format_aspect",
    "real_d_lint_aspect",
    "real_d_typecheck_aspect",
    "real_dart_format_aspect",
    "real_dart_lint_aspect",
    "real_dart_typecheck_aspect",
    "real_dockerfile_lint_aspect",
    "real_docs_aspects",
    "real_docstrfmt_format_aspect",
    "real_dotnet_format_aspect",
    "real_dotnet_lint_aspect",
    "real_dotnet_typecheck_aspect",
    "real_elixir_format_aspect",
    "real_elixir_lint_aspect",
    "real_erlang_format_aspect",
    "real_erlang_lint_aspect",
    "real_erlang_typecheck_aspect",
    "real_flatbuffers_lint_aspect",
    "real_flatbuffers_typecheck_aspect",
    "real_format_aspect",
    "real_fortran_lint_aspect",
    "real_fortran_typecheck_aspect",
    "real_go_format_aspect",
    "real_go_lint_aspect",
    "real_go_typecheck_aspect",
    "real_haskell_format_aspect",
    "real_haskell_lint_aspect",
    "real_haskell_typecheck_aspect",
    "real_html_template_format_aspect",
    "real_html_template_lint_aspect",
    "real_js_eslint_lint_aspect",
    "real_js_gplint_lint_aspect",
    "real_js_graphql_eslint_lint_aspect",
    "real_js_graphql_eslint_typecheck_aspect",
    "real_js_prettier_format_aspect",
    "real_js_redocly_lint_aspect",
    "real_js_remark_format_aspect",
    "real_js_stylelint_lint_aspect",
    "real_js_typecheck_aspect",
    "real_jsonnet_format_aspect",
    "real_jsonnet_lint_aspect",
    "real_julia_format_aspect",
    "real_julia_lint_aspect",
    "real_julia_typecheck_aspect",
    "real_jvm_format_aspect",
    "real_jvm_lint_aspect",
    "real_jvm_typecheck_aspect",
    "real_kotlin_format_aspect",
    "real_kotlin_lint_aspect",
    "real_kotlin_typecheck_aspect",
    "real_kubernetes_lint_aspect",
    "real_latex_format_aspect",
    "real_latex_lint_aspect",
    "real_lint_aspect",
    "real_lua_format_aspect",
    "real_lua_lint_aspect",
    "real_lua_typecheck_aspect",
    "real_make_format_aspect",
    "real_make_lint_aspect",
    "real_nix_format_aspect",
    "real_nix_lint_aspect",
    "real_ocaml_format_aspect",
    "real_ocaml_lint_aspect",
    "real_ocaml_typecheck_aspect",
    "real_oci_image_lint_aspect",
    "real_oci_image_typecheck_aspect",
    "real_perl_format_aspect",
    "real_perl_lint_aspect",
    "real_php_lint_aspect",
    "real_php_typecheck_aspect",
    "real_pkl_format_aspect",
    "real_pkl_lint_aspect",
    "real_pkl_typecheck_aspect",
    "real_powershell_format_aspect",
    "real_powershell_lint_aspect",
    "real_protobuf_format_aspect",
    "real_protobuf_lint_aspect",
    "real_protobuf_typecheck_aspect",
    "real_python_format_aspect",
    "real_python_lint_aspect",
    "real_python_typecheck_aspect",
    "real_rego_format_aspect",
    "real_rego_lint_aspect",
    "real_rego_typecheck_aspect",
    "real_ruby_format_aspect",
    "real_ruby_lint_aspect",
    "real_ruby_typecheck_aspect",
    "real_rust_format_aspect",
    "real_rust_lint_aspect",
    "real_scala_format_aspect",
    "real_scala_lint_aspect",
    "real_scala_typecheck_aspect",
    "real_shell_format_aspect",
    "real_shell_lint_aspect",
    "real_sql_format_aspect",
    "real_sql_lint_aspect",
    "real_swift_format_aspect",
    "real_swift_lint_aspect",
    "real_swift_typecheck_aspect",
    "real_terraform_format_aspect",
    "real_terraform_lint_aspect",
    "real_terraform_typecheck_aspect",
    "real_text_lint_aspect",
    "real_thrift_lint_aspect",
    "real_thrift_typecheck_aspect",
    "real_typecheck_aspect",
    "real_typst_format_aspect",
    "real_typst_lint_aspect",
    "real_vale_lint_aspect",
    "real_xml_lint_aspect",
    "real_yaml_format_aspect",
    "real_yaml_lint_aspect",
    "real_zig_format_aspect",
    "real_zig_lint_aspect",
    "real_zig_typecheck_aspect",
)

visibility(["//core/...", "//tools/..."])

def _label_text(label):
    return strip_canonical(str(label))

def _real_aspect_subject_impl(ctx):
    target = ctx.attr.target
    dx_files = []
    if OutputGroupInfo in target:
        groups = target[OutputGroupInfo]
        if "dx_results" in groups:
            dx_files = sorted(
                groups["dx_results"].to_list(),
                key = lambda f: f.basename,
            )
    basenames = [f.basename for f in dx_files]
    return [
        DefaultInfo(files = depset([])),
        OutputGroupInfo(dx_results = depset(dx_files)),
        DxSubjectInfo(fields = {
            "dx_count": str(len(basenames)),
            "dx_results": ",".join(basenames) if len(basenames) > 0 else "(none)",
            "has_quality_sources": str(QualitySourcesInfo in target),
            "label": _label_text(ctx.attr.target.label),
        }),
    ]

_REAL_ASPECTS = [
    real_cc_format_aspect,
    real_cue_format_aspect,
    real_jsonnet_format_aspect,
    real_fortran_lint_aspect,
    real_jsonnet_lint_aspect,
    real_typst_format_aspect,
    real_typst_lint_aspect,
    real_latex_format_aspect,
    real_lua_format_aspect,
    real_lua_lint_aspect,
    real_ocaml_lint_aspect,
    real_cmake_format_aspect,
    real_make_format_aspect,
    real_cmake_lint_aspect,
    real_haskell_format_aspect,
    real_haskell_lint_aspect,
    real_haskell_typecheck_aspect,
    real_latex_lint_aspect,
    real_pkl_format_aspect,
    real_pkl_lint_aspect,
    real_pkl_typecheck_aspect,
    real_terraform_typecheck_aspect,
    real_cc_lint_aspect,
    real_cc_typecheck_aspect,
    real_lint_aspect,
    real_biome_lint_aspect,
    real_vale_lint_aspect,
    real_nix_format_aspect,
    real_nix_lint_aspect,
    real_ocaml_format_aspect,
    real_ocaml_typecheck_aspect,
    real_kubernetes_lint_aspect,
    real_ansible_lint_aspect,
    real_bicep_format_aspect,
    real_bicep_lint_aspect,
    real_cloudformation_lint_aspect,
    real_sql_format_aspect,
    real_sql_lint_aspect,
    real_format_aspect,
    real_biome_format_aspect,
    real_docstrfmt_format_aspect,
    real_go_format_aspect,
    real_go_lint_aspect,
    real_go_typecheck_aspect,
    real_dotnet_format_aspect,
    real_dotnet_lint_aspect,
    real_dotnet_typecheck_aspect,
    real_dockerfile_lint_aspect,
    real_oci_image_lint_aspect,
    real_oci_image_typecheck_aspect,
    real_make_lint_aspect,
    real_capnp_lint_aspect,
    real_flatbuffers_lint_aspect,
    real_thrift_lint_aspect,
    real_avro_lint_aspect,
    real_js_eslint_lint_aspect,
    real_js_gplint_lint_aspect,
    real_js_graphql_eslint_lint_aspect,
    real_js_redocly_lint_aspect,
    real_js_stylelint_lint_aspect,
    real_js_prettier_format_aspect,
    real_js_remark_format_aspect,
    real_protobuf_format_aspect,
    real_powershell_format_aspect,
    real_powershell_lint_aspect,
    real_protobuf_lint_aspect,
    real_protobuf_typecheck_aspect,
    real_python_lint_aspect,
    real_dart_format_aspect,
    real_dart_lint_aspect,
    real_dart_typecheck_aspect,
    real_d_format_aspect,
    real_d_lint_aspect,
    real_perl_format_aspect,
    real_perl_lint_aspect,
    real_python_format_aspect,
    real_python_typecheck_aspect,
    real_julia_format_aspect,
    real_swift_format_aspect,
    real_swift_lint_aspect,
    real_swift_typecheck_aspect,
    real_zig_format_aspect,
    real_zig_lint_aspect,
    real_julia_lint_aspect,
    real_rego_format_aspect,
    real_rego_lint_aspect,
    real_js_graphql_eslint_typecheck_aspect,
    real_js_typecheck_aspect,
    real_jvm_typecheck_aspect,
    real_d_typecheck_aspect,
    real_fortran_typecheck_aspect,
    real_zig_typecheck_aspect,
    real_rego_typecheck_aspect,
    real_capnp_typecheck_aspect,
    real_flatbuffers_typecheck_aspect,
    real_thrift_typecheck_aspect,
    real_avro_typecheck_aspect,
    real_typecheck_aspect,
    real_cue_typecheck_aspect,
    real_jvm_lint_aspect,
    real_jvm_format_aspect,
    real_kotlin_format_aspect,
    real_kotlin_lint_aspect,
    real_kotlin_typecheck_aspect,
    real_erlang_format_aspect,
    real_erlang_lint_aspect,
    real_erlang_typecheck_aspect,
    real_elixir_format_aspect,
    real_elixir_lint_aspect,
    real_php_lint_aspect,
    real_php_typecheck_aspect,
    real_julia_typecheck_aspect,
    real_lua_typecheck_aspect,
    real_ruby_typecheck_aspect,
    real_ruby_lint_aspect,
    real_ruby_format_aspect,
    real_rust_lint_aspect,
    real_rust_format_aspect,
    real_scala_format_aspect,
    real_scala_lint_aspect,
    real_shell_format_aspect,
    real_shell_lint_aspect,
    real_terraform_format_aspect,
    real_terraform_lint_aspect,
    real_text_lint_aspect,
    real_html_template_format_aspect,
    real_html_template_lint_aspect,
    real_xml_lint_aspect,
    real_yaml_format_aspect,
    real_yaml_lint_aspect,
]

def _subject_rule(aspects):
    return rule(
        implementation = _real_aspect_subject_impl,
        attrs = {
            "target": attr.label(
                aspects = aspects,
                mandatory = True,
            ),
        },
    )

_real_aspect_subject = _subject_rule(_REAL_ASPECTS)

def real_aspect_subject(target, name = None, **kwargs):
    """Declares the all-aspects subject of target; name defaults to <target name>_subject."""
    _real_aspect_subject(
        name = name or native.package_relative_label(target).name + "_subject",
        target = target,
        **kwargs
    )

_CORE_ASPECTS = [real_lint_aspect, real_biome_lint_aspect, real_vale_lint_aspect, real_format_aspect, real_biome_format_aspect, real_docstrfmt_format_aspect, real_typecheck_aspect]

real_rust_aspect_subject = _subject_rule(_CORE_ASPECTS + [real_rust_lint_aspect, real_rust_format_aspect])

real_go_aspect_subject = _subject_rule(_CORE_ASPECTS + [real_go_lint_aspect, real_go_format_aspect, real_go_typecheck_aspect])

real_d_aspect_subject = _subject_rule(_CORE_ASPECTS + [real_d_lint_aspect, real_d_format_aspect, real_d_typecheck_aspect])

real_zig_aspect_subject = _subject_rule(_CORE_ASPECTS + [real_zig_lint_aspect, real_zig_format_aspect, real_zig_typecheck_aspect])

real_ruby_aspect_subject = _subject_rule(_CORE_ASPECTS + [real_ruby_lint_aspect, real_ruby_format_aspect, real_ruby_typecheck_aspect])

real_haskell_aspect_subject = _subject_rule(_CORE_ASPECTS + [real_haskell_lint_aspect, real_haskell_format_aspect, real_haskell_typecheck_aspect])

real_ocaml_aspect_subject = _subject_rule(_CORE_ASPECTS + [real_ocaml_lint_aspect, real_ocaml_format_aspect, real_ocaml_typecheck_aspect])

real_jvm_aspect_subject = _subject_rule([android_sdk_aspect] + _CORE_ASPECTS + [real_jvm_lint_aspect, real_jvm_format_aspect, real_jvm_typecheck_aspect])

real_kotlin_aspect_subject = _subject_rule(_CORE_ASPECTS + [real_kotlin_format_aspect, real_kotlin_lint_aspect, real_kotlin_typecheck_aspect])

real_scala_aspect_subject = _subject_rule(_CORE_ASPECTS + [real_jvm_lint_aspect, real_jvm_format_aspect, real_scala_format_aspect, real_scala_lint_aspect, real_scala_typecheck_aspect])

real_beam_aspect_subject = _subject_rule(_CORE_ASPECTS + [real_erlang_lint_aspect, real_erlang_format_aspect, real_erlang_typecheck_aspect, real_elixir_format_aspect, real_elixir_lint_aspect])

real_dotnet_aspect_subject = _subject_rule(_CORE_ASPECTS + [real_dotnet_lint_aspect, real_dotnet_format_aspect, real_dotnet_typecheck_aspect])

real_js_aspect_subject = _subject_rule(_CORE_ASPECTS + [real_js_eslint_lint_aspect, real_js_gplint_lint_aspect, real_js_graphql_eslint_lint_aspect, real_js_redocly_lint_aspect, real_js_stylelint_lint_aspect, real_js_prettier_format_aspect, real_js_remark_format_aspect, real_js_graphql_eslint_typecheck_aspect, real_js_typecheck_aspect])

real_python_aspect_subject = _subject_rule(_CORE_ASPECTS + [real_python_lint_aspect, real_python_format_aspect, real_python_typecheck_aspect])

real_cc_aspect_subject = _subject_rule(_CORE_ASPECTS + [real_cc_lint_aspect, real_cc_format_aspect, real_cc_typecheck_aspect])

real_yaml_aspect_subject = _subject_rule(_CORE_ASPECTS + [real_yaml_lint_aspect, real_yaml_format_aspect])

real_sql_aspect_subject = _subject_rule(_CORE_ASPECTS + [real_sql_lint_aspect, real_sql_format_aspect])

real_core_aspect_subject = _subject_rule(_CORE_ASPECTS)

REAL_SUBJECT_BY_CLASS = {
    "api_spec": real_js_aspect_subject,
    "asciidoc": real_core_aspect_subject,
    "avro": _real_aspect_subject,
    "ansible": _real_aspect_subject,
    "bicep": _real_aspect_subject,
    "capnp": _real_aspect_subject,
    "cloudformation": _real_aspect_subject,
    "cmake": _real_aspect_subject,
    "dockerfile": _real_aspect_subject,
    "helm": _real_aspect_subject,
    "kubernetes": _real_aspect_subject,
    "lua": _real_aspect_subject,
    "make": _real_aspect_subject,
    "markdown": real_core_aspect_subject,
    "terraform": _real_aspect_subject,
    "c": real_cc_aspect_subject,
    "csharp": real_dotnet_aspect_subject,
    "d": real_d_aspect_subject,
    "cuda": real_cc_aspect_subject,
    "cue": _real_aspect_subject,
    "pkl": _real_aspect_subject,
    "flatbuffers": _real_aspect_subject,
    "protobuf": _real_aspect_subject,
    "fortran": _real_aspect_subject,
    "elixir": real_beam_aspect_subject,
    "erlang": real_beam_aspect_subject,
    "javascript": real_js_aspect_subject,
    "julia": _real_aspect_subject,
    "latex": _real_aspect_subject,
    "jsonnet": _real_aspect_subject,
    "fsharp": real_dotnet_aspect_subject,
    "go": real_go_aspect_subject,
    "haskell": real_haskell_aspect_subject,
    "java": real_jvm_aspect_subject,
    "kotlin": real_kotlin_aspect_subject,
    "objc": real_cc_aspect_subject,
    "oci_image": _real_aspect_subject,
    "ocaml": real_ocaml_aspect_subject,
    "perl": _real_aspect_subject,
    "php": _real_aspect_subject,
    "python": real_python_aspect_subject,
    "qml": real_cc_aspect_subject,
    "powershell": _real_aspect_subject,
    "rego": _real_aspect_subject,
    "rst": real_core_aspect_subject,
    "shell": _real_aspect_subject,
    "ruby": real_ruby_aspect_subject,
    "rust": real_rust_aspect_subject,
    "scala": real_scala_aspect_subject,
    "sql": real_sql_aspect_subject,
    "swift": _real_aspect_subject,
    "starlark": real_core_aspect_subject,
    "toml": real_core_aspect_subject,
    "typescript": real_js_aspect_subject,
    "thrift": _real_aspect_subject,
    "typst": _real_aspect_subject,
    "yaml": real_yaml_aspect_subject,
    "zig": real_zig_aspect_subject,
}

def _real_docs_subject_impl(ctx):
    target = ctx.attr.target
    shards = []
    if OutputGroupInfo in target and "dx_docs_shards" in target[OutputGroupInfo]:
        shards = sorted([f.short_path for f in target[OutputGroupInfo]["dx_docs_shards"].to_list()])
    results = []
    if OutputGroupInfo in target and "dx_results" in target[OutputGroupInfo]:
        results = sorted([f.basename for f in target[OutputGroupInfo]["dx_results"].to_list()])
    sites = []
    if OutputGroupInfo in target and "dx_docs_sites" in target[OutputGroupInfo]:
        sites = sorted([f.basename for f in target[OutputGroupInfo]["dx_docs_sites"].to_list()])
    return [
        DefaultInfo(files = depset([])),
        DxSubjectInfo(fields = {
            "docs_shard_count": str(len(shards)),
            "docs_shards": ",".join(shards) if shards else "(none)",
            "dx_docs_sites": ",".join(sites) if sites else "(none)",
            "dx_results": ",".join(results) if results else "(none)",
            "label": _label_text(target.label),
        }),
    ]

real_docs_subject = rule(
    implementation = _real_docs_subject_impl,
    doc = "Observes the docs shards that the docs aspects build for a target.",
    attrs = {
        "target": attr.label(aspects = real_docs_aspects, mandatory = True),
    },
)

def _real_docs_shard_files_impl(ctx):
    return [DefaultInfo(files = ctx.attr.target[OutputGroupInfo][ctx.attr.group])]

real_docs_shard_files = rule(
    implementation = _real_docs_shard_files_impl,
    doc = "Exposes one output group that the docs aspects build for a target.",
    attrs = {
        "group": attr.string(default = "dx_docs_shards"),
        "target": attr.label(aspects = real_docs_aspects, mandatory = True),
    },
)
