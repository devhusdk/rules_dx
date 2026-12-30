"""The rules that run the format and lint aspects of each language on a fixture."""

load("//ansible/private/quality:ansible.bzl", "real_ansible_format_aspect", "real_ansible_lint_aspect")
load("//avro/private/quality:avro.bzl", "real_avro_lint_aspect")
load("//bicep/private/quality:bicep.bzl", "real_bicep_format_aspect", "real_bicep_lint_aspect")
load("//capnproto/private/quality:capnproto.bzl", "real_capnp_lint_aspect")
load("//cc/private/quality:cc.bzl", "real_cc_format_aspect", "real_cc_lint_aspect")
load("//cloudformation/private/quality:cloudformation.bzl", "real_cloudformation_lint_aspect")
load("//cmake/private/quality:cmake.bzl", "real_cmake_format_aspect", "real_cmake_lint_aspect")
load("//core/quality:families/protobuf.bzl", "real_protobuf_format_aspect", "real_protobuf_lint_aspect")
load("//core/testing:config_subject.bzl", "config_subject_rule")
load("//d/private/quality:d.bzl", "real_d_lint_aspect")
load("//dart/private/quality:dart.bzl", "real_dart_format_aspect", "real_dart_lint_aspect")
load("//dockerfile/private/quality:dockerfile.bzl", "real_dockerfile_lint_aspect")
load("//dotnet/private/quality:dotnet.bzl", "real_dotnet_format_aspect", "real_dotnet_lint_aspect")
load("//erlang/private/quality:beam.bzl", "real_elixir_format_aspect", "real_elixir_lint_aspect", "real_erlang_format_aspect", "real_erlang_lint_aspect")
load("//flatbuffers/private/quality:flatbuffers.bzl", "real_flatbuffers_lint_aspect")
load("//fortran/private/quality:fortran.bzl", "real_fortran_lint_aspect")
load("//go/private/quality:go.bzl", "real_go_format_aspect", "real_go_lint_aspect")
load("//haskell/private/quality:haskell.bzl", "real_haskell_format_aspect", "real_haskell_lint_aspect")
load("//java/private/quality:jvm.bzl", "real_bytecode_lint_aspect", "real_jvm_format_aspect", "real_jvm_lint_aspect")
load("//javascript/private/quality:js.bzl", "real_js_eslint_lint_aspect", "real_js_graphql_eslint_lint_aspect", "real_js_prettier_format_aspect", "real_js_redocly_lint_aspect", "real_js_remark_format_aspect", "real_js_stylelint_lint_aspect")
load("//julia/private/quality:julia.bzl", "real_julia_format_aspect", "real_julia_lint_aspect")
load("//kotlin/private/quality:kotlin.bzl", "real_kotlin_format_aspect", "real_kotlin_lint_aspect")
load("//kubernetes/private/quality:kubernetes.bzl", "real_kubernetes_lint_aspect")
load("//lua/private/quality:lua.bzl", "real_lua_format_aspect", "real_lua_lint_aspect")
load("//make/private/quality:make.bzl", "real_make_format_aspect", "real_make_lint_aspect")
load("//ocaml/private/quality:ocaml.bzl", "real_ocaml_format_aspect", "real_ocaml_lint_aspect")
load("//perl/private/quality:perl.bzl", "real_perl_format_aspect", "real_perl_lint_aspect")
load("//php/private/quality:php.bzl", "real_php_lint_aspect")
load("//powershell/private/quality:powershell.bzl", "real_powershell_format_aspect", "real_powershell_lint_aspect")
load("//python/private/quality:python.bzl", "real_python_format_aspect", "real_python_lint_aspect")
load("//rego/private/quality:rego.bzl", "real_rego_format_aspect", "real_rego_lint_aspect")
load("//ruby/private/quality:ruby.bzl", "real_ruby_format_aspect", "real_ruby_lint_aspect")
load("//rust/private/quality:rust.bzl", "real_rust_format_aspect", "real_rust_lint_aspect")
load("//scala/private/quality:scala.bzl", "real_scala_format_aspect", "real_scala_lint_aspect")
load("//sql/private/quality:sql.bzl", "real_sql_format_aspect", "real_sql_lint_aspect")
load("//swift/private/quality:swift.bzl", "real_swift_format_aspect", "real_swift_lint_aspect")
load("//terraform/private/quality:terraform.bzl", "real_terraform_format_aspect", "real_terraform_lint_aspect")
load("//thrift/private/quality:thrift.bzl", "real_thrift_lint_aspect")
load("//zig/private/quality:zig.bzl", "real_zig_format_aspect", "real_zig_lint_aspect")

visibility(["//..."])

QUALITY_ASPECTS = {
    "ansible": {
        "format": [real_ansible_format_aspect],
        "lint": [real_ansible_lint_aspect],
    },
    "avro": {
        "lint": [real_avro_lint_aspect],
    },
    "bicep": {
        "format": [real_bicep_format_aspect],
        "lint": [real_bicep_lint_aspect],
    },
    "capnproto": {
        "lint": [real_capnp_lint_aspect],
    },
    "cc": {
        "format": [real_cc_format_aspect],
        "lint": [real_cc_lint_aspect],
    },
    "cloudformation": {
        "lint": [real_cloudformation_lint_aspect],
    },
    "cmake": {
        "format": [real_cmake_format_aspect],
        "lint": [real_cmake_lint_aspect],
    },
    "d": {
        "lint": [real_d_lint_aspect],
    },
    "dart": {
        "format": [real_dart_format_aspect],
        "lint": [real_dart_lint_aspect],
    },
    "dockerfile": {
        "lint": [real_dockerfile_lint_aspect],
    },
    "dotnet": {
        "format": [real_dotnet_format_aspect],
        "lint": [real_dotnet_lint_aspect],
    },
    "elixir": {
        "format": [real_elixir_format_aspect],
        "lint": [real_elixir_lint_aspect],
    },
    "erlang": {
        "format": [real_erlang_format_aspect],
        "lint": [real_erlang_lint_aspect],
    },
    "flatbuffers": {
        "lint": [real_flatbuffers_lint_aspect],
    },
    "fortran": {
        "lint": [real_fortran_lint_aspect],
    },
    "go": {
        "format": [real_go_format_aspect],
        "lint": [real_go_lint_aspect],
    },
    "haskell": {
        "format": [real_haskell_format_aspect],
        "lint": [real_haskell_lint_aspect],
    },
    "java": {
        "format": [real_jvm_format_aspect],
        "lint": [real_jvm_lint_aspect, real_bytecode_lint_aspect],
    },
    "javascript": {
        "format": [
            real_js_prettier_format_aspect,
            real_js_remark_format_aspect,
        ],
        "lint": [
            real_js_eslint_lint_aspect,
            real_js_graphql_eslint_lint_aspect,
            real_js_redocly_lint_aspect,
            real_js_stylelint_lint_aspect,
        ],
    },
    "julia": {
        "format": [real_julia_format_aspect],
        "lint": [real_julia_lint_aspect],
    },
    "kotlin": {
        "format": [real_kotlin_format_aspect],
        "lint": [real_kotlin_lint_aspect],
    },
    "kubernetes": {
        "lint": [real_kubernetes_lint_aspect],
    },
    "lua": {
        "format": [real_lua_format_aspect],
        "lint": [real_lua_lint_aspect],
    },
    "make": {
        "format": [real_make_format_aspect],
        "lint": [real_make_lint_aspect],
    },
    "ocaml": {
        "format": [real_ocaml_format_aspect],
        "lint": [real_ocaml_lint_aspect],
    },
    "perl": {
        "format": [real_perl_format_aspect],
        "lint": [real_perl_lint_aspect],
    },
    "php": {
        "lint": [real_php_lint_aspect],
    },
    "powershell": {
        "format": [real_powershell_format_aspect],
        "lint": [real_powershell_lint_aspect],
    },
    "protobuf": {
        "format": [real_protobuf_format_aspect],
        "lint": [real_protobuf_lint_aspect],
    },
    "python": {
        "format": [real_python_format_aspect],
        "lint": [real_python_lint_aspect],
    },
    "rego": {
        "format": [real_rego_format_aspect],
        "lint": [real_rego_lint_aspect],
    },
    "ruby": {
        "format": [real_ruby_format_aspect],
        "lint": [real_ruby_lint_aspect],
    },
    "rust": {
        "format": [real_rust_format_aspect],
        "lint": [real_rust_lint_aspect],
    },
    "scala": {
        "format": [real_scala_format_aspect],
        "lint": [real_scala_lint_aspect],
    },
    "sql": {
        "format": [real_sql_format_aspect],
        "lint": [real_sql_lint_aspect],
    },
    "swift": {
        "format": [real_swift_format_aspect],
        "lint": [real_swift_lint_aspect],
    },
    "terraform": {
        "format": [real_terraform_format_aspect],
        "lint": [real_terraform_lint_aspect],
    },
    "thrift": {
        "lint": [real_thrift_lint_aspect],
    },
    "zig": {
        "format": [real_zig_format_aspect],
        "lint": [real_zig_lint_aspect],
    },
}

ansible_format_subject = config_subject_rule(QUALITY_ASPECTS["ansible"]["format"])

ansible_lint_subject = config_subject_rule(QUALITY_ASPECTS["ansible"]["lint"])

avro_lint_subject = config_subject_rule(QUALITY_ASPECTS["avro"]["lint"])

bicep_format_subject = config_subject_rule(QUALITY_ASPECTS["bicep"]["format"])

bicep_lint_subject = config_subject_rule(QUALITY_ASPECTS["bicep"]["lint"])

capnproto_lint_subject = config_subject_rule(QUALITY_ASPECTS["capnproto"]["lint"])

cc_format_subject = config_subject_rule(QUALITY_ASPECTS["cc"]["format"])

cc_lint_subject = config_subject_rule(QUALITY_ASPECTS["cc"]["lint"])

cloudformation_lint_subject = config_subject_rule(QUALITY_ASPECTS["cloudformation"]["lint"])

cmake_format_subject = config_subject_rule(QUALITY_ASPECTS["cmake"]["format"])

cmake_lint_subject = config_subject_rule(QUALITY_ASPECTS["cmake"]["lint"])

d_lint_subject = config_subject_rule(QUALITY_ASPECTS["d"]["lint"])

dart_format_subject = config_subject_rule(QUALITY_ASPECTS["dart"]["format"])

dart_lint_subject = config_subject_rule(QUALITY_ASPECTS["dart"]["lint"])

dockerfile_lint_subject = config_subject_rule(QUALITY_ASPECTS["dockerfile"]["lint"])

dotnet_format_subject = config_subject_rule(QUALITY_ASPECTS["dotnet"]["format"])

dotnet_lint_subject = config_subject_rule(QUALITY_ASPECTS["dotnet"]["lint"])

elixir_format_subject = config_subject_rule(QUALITY_ASPECTS["elixir"]["format"])

elixir_lint_subject = config_subject_rule(QUALITY_ASPECTS["elixir"]["lint"])

erlang_format_subject = config_subject_rule(QUALITY_ASPECTS["erlang"]["format"])

erlang_lint_subject = config_subject_rule(QUALITY_ASPECTS["erlang"]["lint"])

flatbuffers_lint_subject = config_subject_rule(QUALITY_ASPECTS["flatbuffers"]["lint"])

fortran_lint_subject = config_subject_rule(QUALITY_ASPECTS["fortran"]["lint"])

go_format_subject = config_subject_rule(QUALITY_ASPECTS["go"]["format"])

go_lint_subject = config_subject_rule(QUALITY_ASPECTS["go"]["lint"])

haskell_format_subject = config_subject_rule(QUALITY_ASPECTS["haskell"]["format"])

haskell_lint_subject = config_subject_rule(QUALITY_ASPECTS["haskell"]["lint"])

java_format_subject = config_subject_rule(QUALITY_ASPECTS["java"]["format"])

java_lint_subject = config_subject_rule(QUALITY_ASPECTS["java"]["lint"])

javascript_format_subject = config_subject_rule(QUALITY_ASPECTS["javascript"]["format"])

javascript_lint_subject = config_subject_rule(QUALITY_ASPECTS["javascript"]["lint"])

julia_format_subject = config_subject_rule(QUALITY_ASPECTS["julia"]["format"])

julia_lint_subject = config_subject_rule(QUALITY_ASPECTS["julia"]["lint"])

kotlin_format_subject = config_subject_rule(QUALITY_ASPECTS["kotlin"]["format"])

kotlin_lint_subject = config_subject_rule(QUALITY_ASPECTS["kotlin"]["lint"])

kubernetes_lint_subject = config_subject_rule(QUALITY_ASPECTS["kubernetes"]["lint"])

lua_format_subject = config_subject_rule(QUALITY_ASPECTS["lua"]["format"])

lua_lint_subject = config_subject_rule(QUALITY_ASPECTS["lua"]["lint"])

make_format_subject = config_subject_rule(QUALITY_ASPECTS["make"]["format"])

make_lint_subject = config_subject_rule(QUALITY_ASPECTS["make"]["lint"])

ocaml_format_subject = config_subject_rule(QUALITY_ASPECTS["ocaml"]["format"])

ocaml_lint_subject = config_subject_rule(QUALITY_ASPECTS["ocaml"]["lint"])

perl_format_subject = config_subject_rule(QUALITY_ASPECTS["perl"]["format"])

perl_lint_subject = config_subject_rule(QUALITY_ASPECTS["perl"]["lint"])

php_lint_subject = config_subject_rule(QUALITY_ASPECTS["php"]["lint"])

powershell_format_subject = config_subject_rule(QUALITY_ASPECTS["powershell"]["format"])

powershell_lint_subject = config_subject_rule(QUALITY_ASPECTS["powershell"]["lint"])

protobuf_format_subject = config_subject_rule(QUALITY_ASPECTS["protobuf"]["format"])

protobuf_lint_subject = config_subject_rule(QUALITY_ASPECTS["protobuf"]["lint"])

python_format_subject = config_subject_rule(QUALITY_ASPECTS["python"]["format"])

python_lint_subject = config_subject_rule(QUALITY_ASPECTS["python"]["lint"])

rego_format_subject = config_subject_rule(QUALITY_ASPECTS["rego"]["format"])

rego_lint_subject = config_subject_rule(QUALITY_ASPECTS["rego"]["lint"])

ruby_format_subject = config_subject_rule(QUALITY_ASPECTS["ruby"]["format"])

ruby_lint_subject = config_subject_rule(QUALITY_ASPECTS["ruby"]["lint"])

rust_format_subject = config_subject_rule(QUALITY_ASPECTS["rust"]["format"])

rust_lint_subject = config_subject_rule(QUALITY_ASPECTS["rust"]["lint"])

scala_format_subject = config_subject_rule(QUALITY_ASPECTS["scala"]["format"])

scala_lint_subject = config_subject_rule(QUALITY_ASPECTS["scala"]["lint"])

sql_format_subject = config_subject_rule(QUALITY_ASPECTS["sql"]["format"])

sql_lint_subject = config_subject_rule(QUALITY_ASPECTS["sql"]["lint"])

swift_format_subject = config_subject_rule(QUALITY_ASPECTS["swift"]["format"])

swift_lint_subject = config_subject_rule(QUALITY_ASPECTS["swift"]["lint"])

terraform_format_subject = config_subject_rule(QUALITY_ASPECTS["terraform"]["format"])

terraform_lint_subject = config_subject_rule(QUALITY_ASPECTS["terraform"]["lint"])

thrift_lint_subject = config_subject_rule(QUALITY_ASPECTS["thrift"]["lint"])

zig_format_subject = config_subject_rule(QUALITY_ASPECTS["zig"]["format"])

zig_lint_subject = config_subject_rule(QUALITY_ASPECTS["zig"]["lint"])

QUALITY_SUBJECTS = {
    "ansible": {
        "format": ansible_format_subject,
        "lint": ansible_lint_subject,
    },
    "avro": {
        "lint": avro_lint_subject,
    },
    "bicep": {
        "format": bicep_format_subject,
        "lint": bicep_lint_subject,
    },
    "capnproto": {
        "lint": capnproto_lint_subject,
    },
    "cc": {
        "format": cc_format_subject,
        "lint": cc_lint_subject,
    },
    "cloudformation": {
        "lint": cloudformation_lint_subject,
    },
    "cmake": {
        "format": cmake_format_subject,
        "lint": cmake_lint_subject,
    },
    "d": {
        "lint": d_lint_subject,
    },
    "dart": {
        "format": dart_format_subject,
        "lint": dart_lint_subject,
    },
    "dockerfile": {
        "lint": dockerfile_lint_subject,
    },
    "dotnet": {
        "format": dotnet_format_subject,
        "lint": dotnet_lint_subject,
    },
    "elixir": {
        "format": elixir_format_subject,
        "lint": elixir_lint_subject,
    },
    "erlang": {
        "format": erlang_format_subject,
        "lint": erlang_lint_subject,
    },
    "flatbuffers": {
        "lint": flatbuffers_lint_subject,
    },
    "fortran": {
        "lint": fortran_lint_subject,
    },
    "go": {
        "format": go_format_subject,
        "lint": go_lint_subject,
    },
    "haskell": {
        "format": haskell_format_subject,
        "lint": haskell_lint_subject,
    },
    "java": {
        "format": java_format_subject,
        "lint": java_lint_subject,
    },
    "javascript": {
        "format": javascript_format_subject,
        "lint": javascript_lint_subject,
    },
    "julia": {
        "format": julia_format_subject,
        "lint": julia_lint_subject,
    },
    "kotlin": {
        "format": kotlin_format_subject,
        "lint": kotlin_lint_subject,
    },
    "kubernetes": {
        "lint": kubernetes_lint_subject,
    },
    "lua": {
        "format": lua_format_subject,
        "lint": lua_lint_subject,
    },
    "make": {
        "format": make_format_subject,
        "lint": make_lint_subject,
    },
    "ocaml": {
        "format": ocaml_format_subject,
        "lint": ocaml_lint_subject,
    },
    "perl": {
        "format": perl_format_subject,
        "lint": perl_lint_subject,
    },
    "php": {
        "lint": php_lint_subject,
    },
    "powershell": {
        "format": powershell_format_subject,
        "lint": powershell_lint_subject,
    },
    "protobuf": {
        "format": protobuf_format_subject,
        "lint": protobuf_lint_subject,
    },
    "python": {
        "format": python_format_subject,
        "lint": python_lint_subject,
    },
    "rego": {
        "format": rego_format_subject,
        "lint": rego_lint_subject,
    },
    "ruby": {
        "format": ruby_format_subject,
        "lint": ruby_lint_subject,
    },
    "rust": {
        "format": rust_format_subject,
        "lint": rust_lint_subject,
    },
    "scala": {
        "format": scala_format_subject,
        "lint": scala_lint_subject,
    },
    "sql": {
        "format": sql_format_subject,
        "lint": sql_lint_subject,
    },
    "swift": {
        "format": swift_format_subject,
        "lint": swift_lint_subject,
    },
    "terraform": {
        "format": terraform_format_subject,
        "lint": terraform_lint_subject,
    },
    "thrift": {
        "lint": thrift_lint_subject,
    },
    "zig": {
        "format": zig_format_subject,
        "lint": zig_lint_subject,
    },
}
