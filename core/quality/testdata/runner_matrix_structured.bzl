"""Structured cohort matrix cells."""

load(":runner_matrix_tests.bzl", "matrix_case")

visibility("private")

STRUCTURED_CASES = [
    matrix_case(
        name = "matrix_protobuf_format_pass",
        capability = "format",
        tool = "buf",
        binary = "@dx_tools//:buf",
        source_class = "protobuf",
        generated = {
            "matrix/buf_clean.proto": "syntax = \"proto3\";\n\npackage fixtures.v1;\n\nmessage Sample {\n  string greet = 1;\n}\n",
        },
        path_tool_owners = ["buf"],
        path_tool_names = ["diff"],
        path_tool_binaries = ["@dx_prebuilt//:buf_diff"],
    ),
    matrix_case(
        name = "matrix_protobuf_format_fail",
        capability = "format",
        tool = "buf",
        binary = "@dx_tools//:buf",
        source_class = "protobuf",
        generated = {
            "matrix/buf_dirty.proto": "syntax = \"proto3\";\npackage fixtures.v1;\nmessage Sample {string greet=1;}\n",
        },
        path_tool_owners = ["buf"],
        path_tool_names = ["diff"],
        path_tool_binaries = ["@dx_prebuilt//:buf_diff"],
    ),
    matrix_case(
        name = "matrix_protobuf_lint_pass",
        capability = "lint",
        tool = "buf",
        binary = "@dx_tools//:buf",
        source_class = "protobuf",
        generated = {
            "fixtures/v1/buf_lint_clean.proto": "syntax = \"proto3\";\n\npackage fixtures.v1;\n\nmessage Sample {\n  string greet = 1;\n}\n",
        },
    ),
    matrix_case(
        name = "matrix_protobuf_lint_fail",
        capability = "lint",
        tool = "buf",
        binary = "@dx_tools//:buf",
        source_class = "protobuf",
        generated = {
            "matrix/buf_lint_dirty.proto": "syntax = \"proto3\";\n\npackage fixtures.v1;\n\nmessage Sample {\n  string greet = 1;\n}\n",
        },
    ),
    matrix_case(
        name = "matrix_protobuf_lint_former_warning_tier",
        capability = "lint",
        tool = "buf",
        binary = "@dx_tools//:buf",
        source_class = "protobuf",
        generated = {
            "fixtures/billing/ledger.proto": "syntax = \"proto3\";\n\npackage fixtures.billing;\n\nenum Kind {\n  CASH = 0;\n}\n\nmessage Entry {\n  Kind kind = 1;\n}\n\nservice Ledger {\n  rpc Get(Entry) returns (Entry);\n}\n",
        },
    ),
    matrix_case(
        name = "matrix_protobuf_lint_import_cycle",
        capability = "lint",
        tool = "buf",
        binary = "@dx_tools//:buf",
        source_class = "protobuf",
        generated = {
            "fixtures/v1/cycle_head.proto": "syntax = \"proto3\";\n\npackage fixtures.v1;\n\nimport \"fixtures/v2/cycle_mid.proto\";\n\nmessage Head {\n  fixtures.v2.Mid mid = 1;\n}\n",
            "fixtures/v1/cycle_tail.proto": "syntax = \"proto3\";\n\npackage fixtures.v1;\n\nmessage Tail {\n  string name = 1;\n}\n",
            "fixtures/v2/cycle_mid.proto": "syntax = \"proto3\";\n\npackage fixtures.v2;\n\nimport \"fixtures/v1/cycle_tail.proto\";\n\nmessage Mid {\n  fixtures.v1.Tail tail = 1;\n}\n",
        },
        path = "fixtures/v1/cycle_head.proto,fixtures/v1/cycle_tail.proto,fixtures/v2/cycle_mid.proto",
    ),
    matrix_case(
        name = "matrix_protobuf_typecheck_pass",
        capability = "typecheck",
        tool = "buf",
        binary = "@dx_tools//:buf",
        source_class = "protobuf",
        generated = {
            "fixtures/v1/buf_typecheck_clean.proto": "syntax = \"proto3\";\n\npackage fixtures.v1;\n\nmessage Sample {\n  string greet = 1;\n}\n",
        },
    ),
    matrix_case(
        name = "matrix_protobuf_typecheck_fail",
        capability = "typecheck",
        tool = "buf",
        binary = "@dx_tools//:buf",
        source_class = "protobuf",
        generated = {
            "fixtures/v1/buf_typecheck_dirty.proto": "syntax = \"proto3\";\n\npackage fixtures.v1;\n\nmessage Sample {\n  Nope greet = 1;\n}\n",
        },
    ),
    matrix_case(
        name = "matrix_flatbuffers_lint_pass",
        capability = "lint",
        tool = "flatc",
        binary = "@dx_prebuilt//:flatc",
        source_class = "flatbuffers",
        generated = {
            "core/quality/testdata/matrix/flatbuffers_pass/main.fbs": "include \"common.fbs\";\n\nnamespace fixtures;\n\ntable Sample {\n  common:Common;\n}\n",
        },
        siblings = [
            ":matrix/flatbuffers_pass/common.fbs",
        ],
    ),
    matrix_case(
        name = "matrix_flatbuffers_typecheck_pass",
        capability = "typecheck",
        tool = "flatc",
        binary = "@dx_prebuilt//:flatc",
        source_class = "flatbuffers",
        generated = {
            "core/quality/testdata/matrix/flatbuffers_pass/main.fbs": "include \"common.fbs\";\n\nnamespace fixtures;\n\ntable Sample {\n  common:Common;\n}\n",
        },
        siblings = [
            ":matrix/flatbuffers_pass/common.fbs",
        ],
    ),
    matrix_case(
        name = "matrix_flatbuffers_typecheck_semantic_fail",
        capability = "typecheck",
        tool = "flatc",
        binary = "@dx_prebuilt//:flatc",
        source_class = "flatbuffers",
        generated = {
            "matrix/flatbuffers_semantic.fbs": "table Sample {\n  x:Nope;\n}\n",
        },
    ),
    matrix_case(
        name = "matrix_flatbuffers_typecheck_warning_clean",
        capability = "typecheck",
        tool = "flatc",
        binary = "@dx_prebuilt//:flatc",
        source_class = "flatbuffers",
        generated = {
            "matrix/flatbuffers_warning.fbs": "table Sample {\n  camelCase:int;\n}\n",
        },
        platforms = ["linux_x86_64"],
    ),
    matrix_case(
        name = "matrix_flatbuffers_lint_warning_fail",
        capability = "lint",
        tool = "flatc",
        binary = "@dx_prebuilt//:flatc",
        source_class = "flatbuffers",
        generated = {
            "matrix/flatbuffers_warning.fbs": "table Sample {\n  camelCase:int;\n}\n",
        },
        platforms = ["linux_x86_64"],
    ),
    matrix_case(
        name = "matrix_flatbuffers_lint_semantic_fail",
        capability = "lint",
        tool = "flatc",
        binary = "@dx_prebuilt//:flatc",
        source_class = "flatbuffers",
        generated = {
            "matrix/flatbuffers_semantic.fbs": "table Sample {\n  x:Nope;\n}\n",
        },
    ),
    matrix_case(
        name = "matrix_flatbuffers_lint_syntax_error",
        capability = "lint",
        tool = "flatc",
        binary = "@dx_prebuilt//:flatc",
        source_class = "flatbuffers",
        generated = {
            "matrix/flatbuffers_syntax.fbs": "table Sample {\n  x int;\n}\n",
        },
        platforms = ["linux_x86_64"],
    ),
    matrix_case(
        name = "matrix_flatbuffers_lint_include_undeclared",
        capability = "lint",
        tool = "flatc",
        binary = "@dx_prebuilt//:flatc",
        source_class = "flatbuffers",
        generated = {
            "matrix/flatbuffers_include.fbs": "include \"undeclared.fbs\";\n\ntable Sample {\n  x:int;\n}\n",
        },
        platforms = ["linux_x86_64"],
    ),
    matrix_case(
        name = "matrix_capnp_lint_pass",
        capability = "lint",
        tool = "capnp",
        binary = "@dx_prebuilt//:capnp",
        source_class = "capnp",
        generated = {
            "core/quality/testdata/matrix/capnp_pass/main.capnp": "@0xd0b9ad1f14bf0b37;\n\nusing Cxx = import \"/capnp/c++.capnp\";\n$Cxx.namespace(\"fixtures\");\n\nusing Base = import \"base.capnp\";\nusing Abs = import \"/core/quality/testdata/matrix/capnp_pass/base.capnp\";\n\nstruct Sample {\n  base @0 :Base.Base;\n  again @1 :Abs.Base;\n}\n",
        },
        siblings = [
            ":matrix/capnp_pass/base.capnp",
        ],
        staged_siblings = {
            "@dx_capnproto//src/capnp:capnp_system_library": "/src/capnp/:capnp/",
        },
    ),
    matrix_case(
        name = "matrix_capnp_lint_java_annotation_pass",
        capability = "lint",
        tool = "capnp",
        binary = "@dx_prebuilt//:capnp",
        source_class = "capnp",
        generated = {
            "core/quality/testdata/matrix/capnp_java/main.capnp": "@0xe3c1a4b7d9f20586;\n\nusing Java = import \"/capnp/java.capnp\";\n$Java.package(\"fixtures\");\n$Java.outerClassname(\"Sample\");\n\nstruct Item {\n  id @0 :UInt32;\n}\n",
        },
        staged_siblings = {
            "@dx_capnproto//src/capnp:capnp_system_library": "/src/capnp/:capnp/",
            "@dx_capnproto_java//:compiler/src/main/schema/capnp/java.capnp": "/schema/capnp/:capnp/",
        },
    ),
    matrix_case(
        name = "matrix_capnp_typecheck_pass",
        capability = "typecheck",
        tool = "capnp",
        binary = "@dx_prebuilt//:capnp",
        source_class = "capnp",
        generated = {
            "core/quality/testdata/matrix/capnp_pass/main.capnp": "@0xd0b9ad1f14bf0b37;\n\nusing Cxx = import \"/capnp/c++.capnp\";\n$Cxx.namespace(\"fixtures\");\n\nusing Base = import \"base.capnp\";\nusing Abs = import \"/core/quality/testdata/matrix/capnp_pass/base.capnp\";\n\nstruct Sample {\n  base @0 :Base.Base;\n  again @1 :Abs.Base;\n}\n",
        },
        siblings = [
            ":matrix/capnp_pass/base.capnp",
        ],
        staged_siblings = {
            "@dx_capnproto//src/capnp:capnp_system_library": "/src/capnp/:capnp/",
        },
    ),
    matrix_case(
        name = "matrix_capnp_typecheck_semantic_fail",
        capability = "typecheck",
        tool = "capnp",
        binary = "@dx_prebuilt//:capnp",
        source_class = "capnp",
        generated = {
            "matrix/capnp_semantic.capnp": "@0xc0b9ad1f14bf0b38;\n\nstruct Sample {\n  x @0 :Nope;\n}\n",
        },
    ),
    matrix_case(
        name = "matrix_capnp_lint_semantic_fail",
        capability = "lint",
        tool = "capnp",
        binary = "@dx_prebuilt//:capnp",
        source_class = "capnp",
        generated = {
            "matrix/capnp_semantic.capnp": "@0xc0b9ad1f14bf0b38;\n\nstruct Sample {\n  x @0 :Nope;\n}\n",
        },
    ),
    matrix_case(
        name = "matrix_capnp_lint_syntax_error",
        capability = "lint",
        tool = "capnp",
        binary = "@dx_prebuilt//:capnp",
        source_class = "capnp",
        generated = {
            "matrix/capnp_syntax.capnp": "@0xc1b9ad1f14bf0b38;\n\nstruct Sample {\n  x @0 UInt8\n}\n",
        },
    ),
    matrix_case(
        name = "matrix_capnp_lint_missing_id",
        capability = "lint",
        tool = "capnp",
        binary = "@dx_prebuilt//:capnp",
        source_class = "capnp",
        generated = {
            "matrix/capnp_missing_id.capnp": "struct Sample {\n  x @0 :UInt8;\n}\n",
        },
    ),
    matrix_case(
        name = "matrix_capnp_lint_import_undeclared",
        capability = "lint",
        tool = "capnp",
        binary = "@dx_prebuilt//:capnp",
        source_class = "capnp",
        generated = {
            "matrix/capnp_import.capnp": "@0xc2b9ad1f14bf0b38;\n\nusing Other = import \"undeclared.capnp\";\n",
        },
    ),
    matrix_case(
        name = "matrix_capnp_lint_import_escape_parent",
        capability = "lint",
        tool = "capnp",
        binary = "@dx_prebuilt//:capnp",
        source_class = "capnp",
        generated = {
            "matrix/capnp_escape_parent.capnp": "@0xc3b9ad1f14bf0b38;\n\nusing Other = import \"../../outside.capnp\";\n",
        },
    ),
    matrix_case(
        name = "matrix_capnp_lint_import_escape_absolute",
        capability = "lint",
        tool = "capnp",
        binary = "@dx_prebuilt//:capnp",
        source_class = "capnp",
        generated = {
            "matrix/capnp_escape_absolute.capnp": "@0xc4b9ad1f14bf0b38;\n\nusing Other = import \"/etc/hostname\";\n",
        },
    ),
    matrix_case(
        name = "matrix_avro_lint_avsc_pass",
        capability = "lint",
        tool = "avro_tools",
        binary = "//java/private/quality/tools:avro_tools",
        source_class = "avro",
        generated = {
            "matrix/avro/ok.avsc": "{\"type\":\"record\",\"name\":\"Sample\",\"namespace\":\"fixtures\",\"fields\":[{\"name\":\"a\",\"type\":\"int\"}]}\n",
        },
    ),
    matrix_case(
        name = "matrix_avro_typecheck_avsc_pass",
        capability = "typecheck",
        tool = "avro_tools",
        binary = "//java/private/quality/tools:avro_tools",
        source_class = "avro",
        generated = {
            "matrix/avro/ok.avsc": "{\"type\":\"record\",\"name\":\"Sample\",\"namespace\":\"fixtures\",\"fields\":[{\"name\":\"a\",\"type\":\"int\"}]}\n",
        },
    ),
    matrix_case(
        name = "matrix_avro_lint_avsc_undefined_name",
        capability = "lint",
        tool = "avro_tools",
        binary = "//java/private/quality/tools:avro_tools",
        source_class = "avro",
        generated = {
            "matrix/avro/undefined.avsc": "{\"type\":\"record\",\"name\":\"Sample\",\"namespace\":\"fixtures\",\"fields\":[{\"name\":\"a\",\"type\":\"Nope\"}]}\n",
        },
    ),
    matrix_case(
        name = "matrix_avro_typecheck_avsc_undefined_name",
        capability = "typecheck",
        tool = "avro_tools",
        binary = "//java/private/quality/tools:avro_tools",
        source_class = "avro",
        generated = {
            "matrix/avro/undefined.avsc": "{\"type\":\"record\",\"name\":\"Sample\",\"namespace\":\"fixtures\",\"fields\":[{\"name\":\"a\",\"type\":\"Nope\"}]}\n",
        },
    ),
    matrix_case(
        name = "matrix_avro_lint_avsc_syntax_error",
        capability = "lint",
        tool = "avro_tools",
        binary = "//java/private/quality/tools:avro_tools",
        source_class = "avro",
        generated = {
            "matrix/avro/syntax.avsc": "{\"type\":\"record\",\n \"name\":\"Sample\" \"fields\":[]}\n",
        },
    ),
    matrix_case(
        name = "matrix_avro_lint_avdl_import_pass",
        capability = "lint",
        tool = "avro_tools",
        binary = "//java/private/quality/tools:avro_tools",
        source_class = "avro",
        generated = {
            "core/quality/testdata/matrix/avro_idl/main.avdl": "@namespace(\"fixtures\")\nprotocol P {\n  import schema \"base.avsc\";\n  record Sample { Base b; }\n}\n",
        },
        siblings = [":matrix/avro_idl/base.avsc"],
    ),
    matrix_case(
        name = "matrix_avro_lint_avdl_syntax_error",
        capability = "lint",
        tool = "avro_tools",
        binary = "//java/private/quality/tools:avro_tools",
        source_class = "avro",
        generated = {
            "matrix/avro/syntax.avdl": "@namespace(\"fixtures\")\nprotocol P {\n  record Sample { int a }\n}\n",
        },
    ),
    matrix_case(
        name = "matrix_thrift_lint_pass",
        capability = "lint",
        tool = "thrift",
        binary = "@dx_prebuilt//:thrift",
        source_class = "thrift",
        generated = {
            "core/quality/testdata/matrix/thrift_pass/main.thrift": "include \"base.thrift\"\n\nnamespace cpp fixtures\n\nstruct Sample {\n  1: base.Common common,\n}\n",
        },
        siblings = [
            ":matrix/thrift_pass/base.thrift",
        ],
    ),
    matrix_case(
        name = "matrix_thrift_typecheck_pass",
        capability = "typecheck",
        tool = "thrift",
        binary = "@dx_prebuilt//:thrift",
        source_class = "thrift",
        generated = {
            "core/quality/testdata/matrix/thrift_pass/main.thrift": "include \"base.thrift\"\n\nnamespace cpp fixtures\n\nstruct Sample {\n  1: base.Common common,\n}\n",
        },
        siblings = [
            ":matrix/thrift_pass/base.thrift",
        ],
    ),
    matrix_case(
        name = "matrix_thrift_typecheck_semantic_fail",
        capability = "typecheck",
        tool = "thrift",
        binary = "@dx_prebuilt//:thrift",
        source_class = "thrift",
        generated = {
            "matrix/thrift_semantic.thrift": "struct Sample {\n  1: Nope x,\n}\n",
        },
    ),
    matrix_case(
        name = "matrix_thrift_typecheck_warning_ignored",
        capability = "typecheck",
        tool = "thrift",
        binary = "@dx_prebuilt//:thrift",
        source_class = "thrift",
        generated = {
            "matrix/thrift_warning.thrift": "const i64 Big = 5000000000\n",
        },
    ),
    matrix_case(
        name = "matrix_thrift_lint_warning_fail",
        capability = "lint",
        tool = "thrift",
        binary = "@dx_prebuilt//:thrift",
        source_class = "thrift",
        generated = {
            "matrix/thrift_warning.thrift": "const i64 Big = 5000000000\n",
        },
    ),
    matrix_case(
        name = "matrix_thrift_lint_semantic_fail",
        capability = "lint",
        tool = "thrift",
        binary = "@dx_prebuilt//:thrift",
        source_class = "thrift",
        generated = {
            "matrix/thrift_semantic.thrift": "struct Sample {\n  1: Nope x,\n}\n",
        },
    ),
    matrix_case(
        name = "matrix_thrift_lint_syntax_error",
        capability = "lint",
        tool = "thrift",
        binary = "@dx_prebuilt//:thrift",
        source_class = "thrift",
        generated = {
            "matrix/thrift_syntax.thrift": "struct Sample {\n  1: i32 x\n",
        },
    ),
    matrix_case(
        name = "matrix_thrift_lint_include_undeclared",
        capability = "lint",
        tool = "thrift",
        binary = "@dx_prebuilt//:thrift",
        source_class = "thrift",
        generated = {
            "matrix/thrift_include.thrift": "include \"undeclared.thrift\"\n\nstruct Sample {\n  1: i32 x,\n}\n",
        },
    ),
    matrix_case(
        name = "matrix_qml_format_pass",
        capability = "format",
        tool = "qmlformat",
        binary = "@dx_qt//:qmlformat",
        source_class = "qml",
        generated = {
            "matrix/qmlformat_clean.qml": "import QtQuick\n\nItem {\n    property string greet: \"hello\"\n}\n",
        },
        tool_env = ["qmlformat=RUNFILES_DIR=$TEST_SRCDIR"],
    ),
    matrix_case(
        name = "matrix_qml_format_fail",
        capability = "format",
        tool = "qmlformat",
        binary = "@dx_qt//:qmlformat",
        source_class = "qml",
        generated = {
            "matrix/qmlformat_dirty.qml": "import QtQuick\nItem {   property string greet:\"hello\"\n}\n",
        },
        tool_env = ["qmlformat=RUNFILES_DIR=$TEST_SRCDIR"],
    ),
    matrix_case(
        name = "matrix_erlang_format_syntax",
        capability = "format",
        tool = "erlfmt",
        binary = "//erlang/private/tools:erlfmt",
        source_class = "erlang",
        generated = {
            "matrix/erlfmt_broken.erl": "-module(erlfmt_broken).\n-export([add/2]).\n\nadd(A,B)->A+B.\nbroken(X) -> X +.\n",
        },
    ),
    matrix_case(
        name = "matrix_erlang_lint_profile",
        capability = "lint",
        tool = "elvis",
        binary = "//erlang/private/tools:elvis",
        source_class = "erlang",
        generated = {
            "matrix/elvis_profile_strict/clean.erl": "-module(clean).\n-behaviour(gen_server).\n-export([run/1, wait/0]).\n-export([init/1, handle_call/3, handle_cast/2]).\n\nrun(Fun) ->\n    try Fun() of\n        Result -> {ok, Result}\n    catch\n        error:Reason -> {error, Reason}\n    end.\n\nwait() ->\n    receive\n        Message -> Message\n    after 1000 -> timeout\n    end.\n\ninit(Names) -> {ok, #{names => Names}}.\n\nhandle_call(names, _From, #{names := Names} = State) -> {reply, Names, State}.\n\nhandle_cast(clear, State) -> {noreply, State#{names := []}}.\n",
            "matrix/elvis_profile_strict/dirty.erl": "-module(dirty).\n-export([show/1, pair/1]).\n\nshow(X) -> io:format(\"~p~n\", [X]).\n\npair(X) -> {X, <<\"a\">>}.\n",
            "matrix/elvis_profile_strict/guards.erl": "-module(guards).\n-export([run/1, stop/0, wait/0]).\n\nrun(Fun) ->\n    _Result = (catch Fun()),\n    _Result.\n\nstop() -> throw(stop).\n\nwait() ->\n    receive\n        Message -> Message\n    end.\n",
        },
        config = "//core/quality/configs/elvis:config.config",
    ),
    matrix_case(
        name = "matrix_erlang_lint_syntax",
        capability = "lint",
        tool = "elvis",
        binary = "//erlang/private/tools:elvis",
        source_class = "erlang",
        generated = {
            "matrix/elvis_broken.erl": "-module(elvis_broken).\n-export([add/2]).\n\nadd(A, B) -> A + B.\nbroken(X) -> X +.\n",
        },
    ),
    matrix_case(
        name = "matrix_elixir_format_syntax",
        capability = "format",
        tool = "mix_format",
        binary = "//elixir/private/tools:mix_format",
        source_class = "elixir",
        generated = {
            "matrix/mix_format_broken.ex": "defmodule MixFormatBroken do\n  def add(a, b), do: a * * b\nend\n",
        },
    ),
    matrix_case(
        name = "matrix_elixir_lint_profile",
        capability = "lint",
        tool = "credo",
        binary = "//elixir/private/tools:credo",
        source_class = "elixir",
        generated = {
            "matrix/credo_profile_strict/clean.ex": "defmodule CredoClean do\n  @moduledoc \"Avoids every guard check.\"\n\n  @spec label(map(), String.t()) :: String.t()\n  def label(names, key) do\n    if Map.has_key?(names, key) do\n      String.trim(Map.fetch!(names, key))\n    else\n      key |> String.trim()\n    end\n  end\nend\n",
            "matrix/credo_profile_strict/dirty.ex": "defmodule CredoProfile do\n  def show(a), do: IO.inspect(a)\n\n  def run(a), do: Credo.Check.Params.get(a, :key)\nend\n",
            "matrix/credo_profile_strict/guards.ex": "defmodule CredoGuards do\n  @moduledoc \"Breaks the guard checks.\"\n\n  @spec field(map(), String.t()) :: atom()\n  def field(map, name) do\n    dbg(map)\n    IO.puts(name)\n    Enum.map(map, &elem(&1, 0))\n    String.to_atom(name)\n  end\nend\n",
        },
        config = "//core/quality/configs/credo:config.exs",
    ),
    matrix_case(
        name = "matrix_elixir_lint_syntax",
        capability = "lint",
        tool = "credo",
        binary = "//elixir/private/tools:credo",
        source_class = "elixir",
        generated = {
            "matrix/credo_broken.ex": "defmodule CredoBroken do\n  @moduledoc false\n  def add(a, b), do: a * * b\nend\n",
        },
    ),
    matrix_case(
        name = "matrix_dart_format_syntax",
        capability = "format",
        tool = "dart",
        binary = "//dart/private/tools:dart",
        source_class = "dart",
        generated = {
            "matrix/dart_broken.dart": "void main( {\n",
        },
    ),
    matrix_case(
        name = "matrix_dart_lint_pass",
        capability = "lint",
        tool = "dart",
        binary = "//dart/private/tools:dart",
        source_class = "dart",
        generated = {
            "matrix/dart_lint_clean.dart": "void main() {\n  print(1);\n}\n",
        },
        toolfile_tools = ["dart", "dart"],
        toolfile_srcs = ["//core/quality/tests/testdata:dart_cfg/analysis_options.yaml", "//core/quality/tests/testdata:dart_cfg/package_config.json"],
        toolfile_rels = ["analysis_options.yaml", ".dart_tool/package_config.json"],
    ),
    matrix_case(
        name = "matrix_dart_lint_fail",
        capability = "lint",
        tool = "dart",
        binary = "//dart/private/tools:dart",
        source_class = "dart",
        generated = {
            "matrix/dart_lint_dirty.dart": "class bad_name {}\n\nvoid main() {\n  var unused = 1;\n}\n",
        },
        toolfile_tools = ["dart", "dart"],
        toolfile_srcs = ["//core/quality/tests/testdata:dart_cfg/analysis_options.yaml", "//core/quality/tests/testdata:dart_cfg/package_config.json"],
        toolfile_rels = ["analysis_options.yaml", ".dart_tool/package_config.json"],
    ),
    matrix_case(
        name = "matrix_dart_lint_guards",
        capability = "lint",
        tool = "dart",
        binary = "//dart/private/tools:dart",
        source_class = "dart",
        generated = {
            "matrix/dart_lint_guards.dart": "// ignore_for_file: unused_local_variable\n\nvoid main() {\n  // ignore: type=lint\n  print(1);\n}\n",
        },
        toolfile_tools = ["dart", "dart"],
        toolfile_srcs = ["//core/quality/tests/testdata:dart_cfg/analysis_options.yaml", "//core/quality/tests/testdata:dart_cfg/package_config.json"],
        toolfile_rels = ["analysis_options.yaml", ".dart_tool/package_config.json"],
    ),
    matrix_case(
        name = "matrix_dart_lint_include",
        capability = "lint",
        tool = "dart",
        binary = "//dart/private/tools:dart",
        source_class = "dart",
        generated = {
            "matrix/dart_lint_include.dart": "class bad_name {}\n\nvoid main() {\n  var unused = 1;\n}\n",
        },
        toolfile_tools = ["dart", "dart", "dart"],
        toolfile_srcs = ["//core/quality/tests/testdata:dart_cfg/lints_options.yaml", "//core/quality/tests/testdata:dart_cfg/lints_package_config.json", "//core/quality/tests/testdata:dart_cfg/lints/lib/recommended.yaml"],
        toolfile_rels = ["analysis_options.yaml", ".dart_tool/package_config.json", "lints/lib/recommended.yaml"],
    ),
    matrix_case(
        name = "matrix_dart_typecheck_profile",
        capability = "typecheck",
        tool = "dart",
        binary = "//dart/private/tools:dart",
        source_class = "dart",
        generated = {
            "matrix/dart_profile_strict.dart": "class Box {\n  final dynamic value;\n  Box(this.value);\n}\n\nvoid main() {\n  final Box b = Box(1);\n  final int n = b.value;\n  print(n);\n}\n",
        },
        toolfile_tools = ["dart", "dart"],
        toolfile_srcs = ["//core/quality/configs/dart:config.yaml", "//core/quality/tests/testdata:dart_cfg/package_config.json"],
        toolfile_rels = ["analysis_options.yaml", ".dart_tool/package_config.json"],
    ),
    matrix_case(
        name = "matrix_dart_typecheck_fail",
        capability = "typecheck",
        tool = "dart",
        binary = "//dart/private/tools:dart",
        source_class = "dart",
        generated = {
            "matrix/dart_type_dirty.dart": "void main() {\n  int x = 'a';\n  print(x);\n}\n",
        },
        toolfile_tools = ["dart", "dart"],
        toolfile_srcs = ["//core/quality/tests/testdata:dart_cfg/analysis_options.yaml", "//core/quality/tests/testdata:dart_cfg/package_config.json"],
        toolfile_rels = ["analysis_options.yaml", ".dart_tool/package_config.json"],
    ),
    matrix_case(
        name = "matrix_dart_bad_options",
        capability = "lint",
        tool = "dart",
        binary = "//dart/private/tools:dart",
        source_class = "dart",
        generated = {
            "matrix/dart_bad_options.dart": "void main() {}\n",
        },
        toolfile_tools = ["dart", "dart"],
        toolfile_srcs = ["//core/quality/tests/testdata:dart_cfg/bad_analysis_options.yaml", "//core/quality/tests/testdata:dart_cfg/package_config.json"],
        toolfile_rels = ["analysis_options.yaml", ".dart_tool/package_config.json"],
        runner_failure = True,
    ),
    matrix_case(
        name = "matrix_qml_lint_pass",
        capability = "lint",
        tool = "qmllint",
        source_class = "qml",
        generated = {
            "matrix/qmllint_clean.qml": "import QtQuick\n\nItem {\n    property string greet: \"hello\"\n}\n",
        },
        platforms = ["linux_x86_64"],
        upstream_tools = ["qmllint"],
        upstream_srcs = [":matrix/matrix_qml_lint_pass.upstream.qmllint.txt"],
    ),
    matrix_case(
        name = "matrix_qml_lint_fail",
        capability = "lint",
        tool = "qmllint",
        source_class = "qml",
        generated = {
            "matrix/qmllint_dirty.qml": "import QtQuick\n\nItem {\n    property string greet: foo\n}\n",
        },
        platforms = ["linux_x86_64"],
        upstream_tools = ["qmllint"],
        upstream_srcs = [":matrix/matrix_qml_lint_fail.upstream.qmllint.txt"],
    ),
    matrix_case(
        name = "matrix_qml_lint_binary_pass",
        capability = "lint",
        tool = "qmllint",
        binary = "@dx_qt//:qmllint",
        source_class = "qml",
        generated = {
            "matrix/qmllint_binary_clean.qml": "import QtQuick\n\nItem {\n    property string greet: \"hello\"\n}\n",
        },
        tool_env = ["qmllint=RUNFILES_DIR=$TEST_SRCDIR"],
    ),
    matrix_case(
        name = "matrix_qml_lint_binary_fail",
        capability = "lint",
        tool = "qmllint",
        binary = "@dx_qt//:qmllint",
        source_class = "qml",
        generated = {
            "matrix/qmllint_binary_dirty.qml": "import QtQuick\n\nItem {\n    property string greet: foo\n}\n",
        },
        tool_env = ["qmllint=RUNFILES_DIR=$TEST_SRCDIR"],
    ),
    matrix_case(
        name = "matrix_qml_typecheck_binary_pass",
        capability = "typecheck",
        tool = "qmllint",
        binary = "@dx_qt//:qmllint",
        source_class = "qml",
        generated = {
            "matrix/qmltypecheck_binary_clean.qml": "import QtQuick\n\nItem {\n    property string greet: foo\n}\n",
        },
        platforms = ["linux_x86_64", "linux_arm64", "macos_arm64"],
        tool_env = ["qmllint=RUNFILES_DIR=$TEST_SRCDIR"],
    ),
    matrix_case(
        name = "matrix_qml_typecheck_binary_import",
        capability = "typecheck",
        tool = "qmllint",
        binary = "@dx_qt//:qmllint",
        source_class = "qml",
        generated = {
            "matrix/qmllint_binary_import.qml": "import Nope.Missing\nItem {}\n",
        },
        tool_env = ["qmllint=RUNFILES_DIR=$TEST_SRCDIR"],
    ),
]
