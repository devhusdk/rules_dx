"""Unit and analysis tests for the normalized codegen plans."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test", "target_test")
load("//core/testing:providers.bzl", "DxSubjectInfo")
load("//tools/testing:analysis_actions.bzl", "shard_argv_test")
load(
    ":codegen.bzl",
    "DX_CODEGEN_PLAN_OUTPUT_GROUP",
    "DX_CODEGEN_SHARD_SUFFIX",
    "codegen_conflict_error",
    "codegen_entry",
    "codegen_exec_error",
    "codegen_merge_records",
    "codegen_pair_error",
    "codegen_path_error",
    "codegen_plan_fingerprint",
    "codegen_plan_subject",
    "codegen_record",
    "codegen_record_error",
    "codegen_replaces_error",
)

visibility(["//api_spec/...", "//avro/...", "//capnproto/...", "//core/...", "//flatbuffers/...", "//thrift/..."])

def _record_a():
    return codegen_record(
        "//gen:alpha",
        "rust",
        [codegen_entry("src/alpha.rs", "src", "alpha")],
    )

def _record_b():
    return codegen_record(
        "//gen:beta",
        "rust",
        [codegen_entry("src/beta.rs", "src", "beta")],
    )

def codegen_defs_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "codegen freezes the private output group and shard suffix",
                [
                    DX_CODEGEN_PLAN_OUTPUT_GROUP,
                    DX_CODEGEN_SHARD_SUFFIX,
                ],
                ["dx_codegen_plans", ".dxcodegen.pb"],
            ),
            expect_equal(
                "codegen first pair stays admitted (additions need no allowlist edit)",
                codegen_pair_error("protobuf", "rust"),
                "",
            ),
            expect_equal(
                "codegen admits the openapi/typescript pair that api_spec_codegen_shard emits",
                codegen_pair_error("openapi", "typescript"),
                "",
            ),
            expect_equal(
                "codegen admits the openapi/go pair that api_spec_go_client feeds",
                codegen_pair_error("openapi", "go"),
                "",
            ),
            expect_equal(
                "codegen admits the openapi/python pair that api_spec_python_client feeds",
                codegen_pair_error("openapi", "python"),
                "",
            ),
            expect_equal(
                "codegen admits the openapi/rust pair that api_spec_rust_client feeds",
                codegen_pair_error("openapi", "rust"),
                "",
            ),
            expect_equal(
                "codegen admits the flatbuffers cpp, rust and java pairs and defers other languages",
                [
                    codegen_pair_error("flatbuffers", "cpp") == "",
                    codegen_pair_error("flatbuffers", "rust") == "",
                    codegen_pair_error("flatbuffers", "java") == "",
                    codegen_pair_error("flatbuffers", "python") == "",
                ],
                [True, True, True, False],
            ),
            expect_equal(
                "codegen admits the capnp cpp, rust and java pairs and defers other languages",
                [
                    codegen_pair_error("capnp", "cpp") == "",
                    codegen_pair_error("capnp", "rust") == "",
                    codegen_pair_error("capnp", "java") == "",
                    codegen_pair_error("capnp", "python") == "",
                ],
                [True, True, True, False],
            ),
            expect_equal(
                "codegen admits the thrift cpp, rust and java pairs and defers other languages",
                [
                    codegen_pair_error("thrift", "cpp") == "",
                    codegen_pair_error("thrift", "rust") == "",
                    codegen_pair_error("thrift", "java") == "",
                    codegen_pair_error("thrift", "python") == "",
                ],
                [True, True, True, False],
            ),
            expect_equal(
                "codegen admits the avro cpp and java pairs and defers rust",
                [
                    codegen_pair_error("avro", "cpp") == "",
                    codegen_pair_error("avro", "java") == "",
                    codegen_pair_error("avro", "rust") == "",
                ],
                [True, True, False],
            ),
            expect_equal(
                "codegen_path_error accepts relative paths",
                [codegen_path_error("src/a.rs"), codegen_path_error("a")],
                ["", ""],
            ),
            expect_equal(
                "codegen_path_error rejects empty and absolute paths",
                [
                    codegen_path_error(""),
                    codegen_path_error("/src/a.rs"),
                    codegen_path_error("C:/src/a.rs"),
                ],
                [
                    "invalid codegen path '': must be a non-empty workspace-relative path",
                    "invalid codegen path '/src/a.rs': must not be absolute",
                    "invalid codegen path 'C:/src/a.rs': must not be absolute",
                ],
            ),
            expect_equal(
                "codegen_path_error keeps the drive rung inside the absolute one",
                [
                    codegen_path_error("C:src/a.rs"),
                    codegen_path_error("c:/src/a.rs"),
                    codegen_path_error("C:"),
                    codegen_path_error("C:\\src/a.rs"),
                    codegen_path_error("9:/src/a.rs"),
                    codegen_path_error("src/a:b"),
                    codegen_path_error("src/a.rs"),
                ],
                [
                    "invalid codegen path 'C:src/a.rs': must not be absolute",
                    "invalid codegen path 'c:/src/a.rs': must not be absolute",
                    "invalid codegen path 'C:': must not be absolute",
                    "invalid codegen path 'C:\\src/a.rs': must not be absolute",
                    "",
                    "",
                    "",
                ],
            ),
            expect_equal(
                "codegen_path_error rejects backslashes and dot segments",
                [
                    codegen_path_error("src\\a.rs"),
                    codegen_path_error("src/./a.rs"),
                    codegen_path_error("src/../a.rs"),
                    codegen_path_error("src/\177a.rs"),
                ],
                [
                    "invalid codegen path 'src\\a.rs': must not contain '\\'",
                    "invalid codegen path 'src/./a.rs': must not contain '.' or '..' segments",
                    "invalid codegen path 'src/../a.rs': must not contain '.' or '..' segments",
                    "invalid codegen path 'src/\177a.rs': must not contain a control character",
                ],
            ),
            expect_equal(
                "codegen_entry marks projections read-only with empty exec and replaces by default",
                [codegen_entry("src/a.rs", "src", "a").read_only, codegen_entry("src/a.rs", "src", "a").exec_path, codegen_entry("src/a.rs", "src", "a").replaces],
                [True, "", ""],
            ),
            expect_equal(
                "codegen_exec_error accepts empty logical-only and relative suffixes",
                [codegen_exec_error(""), codegen_exec_error("result_proto.lib.rs"), codegen_exec_error("gen/out.rs")],
                ["", "", ""],
            ),
            expect_equal(
                "codegen_exec_error rejects bad suffixes",
                [
                    codegen_exec_error("/out/a.rs"),
                    codegen_exec_error("src\\a.rs"),
                    codegen_exec_error("src/./a.rs"),
                    codegen_exec_error("a.dxcodegen.pb"),
                    codegen_exec_error("a.DxCodegen.PB"),
                    codegen_exec_error("gen/\001/a.rs"),
                    codegen_exec_error("gen/\302\233/a.rs"),
                ],
                [
                    "invalid codegen exec path '/out/a.rs': must not be absolute",
                    "invalid codegen exec path 'src\\a.rs': must not contain '\\'",
                    "invalid codegen exec path 'src/./a.rs': must not contain '.' or '..' segments",
                    "invalid codegen exec path 'a.dxcodegen.pb': must not use the reserved shard suffix '.dxcodegen.pb'",
                    "invalid codegen exec path 'a.DxCodegen.PB': must not use the reserved shard suffix '.dxcodegen.pb'",
                    "invalid codegen exec path 'gen/\001/a.rs': must not contain a control character",
                    "invalid codegen exec path 'gen/\302\233/a.rs': must not contain a control character",
                ],
            ),
            expect_equal(
                "codegen_record_error accepts a well-formed record",
                codegen_record_error(_record_a()),
                "",
            ),
            expect_equal(
                "codegen_record_error rejects bad producers",
                [
                    codegen_record_error(codegen_record("", "rust", [codegen_entry("a", "b")])),
                    codegen_record_error(codegen_record("gen:alpha", "rust", [codegen_entry("a", "b")])),
                ],
                [
                    "invalid codegen record: producer must be a non-empty label",
                    "invalid codegen record 'gen:alpha': producer must be a label in observation rendering",
                ],
            ),
            expect_equal(
                "codegen_record_error rejects empty language and empty entries",
                [
                    codegen_record_error(codegen_record("//gen:a", "", [codegen_entry("a", "b")])),
                    codegen_record_error(codegen_record("//gen:a", "rust", [])),
                ],
                [
                    "invalid codegen record '//gen:a': language must be a non-empty file class",
                    "invalid codegen record '//gen:a': entries must be non-empty (targets with no contribution carry no record)",
                ],
            ),
            expect_equal(
                "codegen_record_error rejects bad entry paths",
                codegen_record_error(codegen_record("//gen:a", "rust", [codegen_entry("/a", "b")])),
                "invalid codegen record '//gen:a': invalid codegen path '/a': must not be absolute",
            ),
            expect_equal(
                "codegen_record_error rejects bad exec paths",
                codegen_record_error(codegen_record("//gen:a", "rust", [codegen_entry("a", "b", "", "x.dxcodegen.pb")])),
                "invalid codegen record '//gen:a': invalid codegen exec path 'x.dxcodegen.pb': must not use the reserved shard suffix '.dxcodegen.pb'",
            ),
            expect_equal(
                "codegen_replaces_error accepts empty and self-equal contracted paths",
                [
                    codegen_replaces_error("a", "out/a.rs", ""),
                    codegen_replaces_error("a", "out/a.rs", "a"),
                ],
                ["", ""],
            ),
            expect_equal(
                "codegen_replaces_error rejects cross-path and exec-less contracts",
                [
                    codegen_replaces_error("a", "out/a.rs", "b"),
                    codegen_replaces_error("a", "", "a"),
                    codegen_replaces_error("a", "out/a.rs", "/a"),
                ],
                [
                    "invalid codegen replaces 'b': must equal logical path 'a'",
                    "invalid codegen replaces 'a': needs a non-empty exec path binding the replacing artifact",
                    "invalid codegen replaces '/a': must not be absolute",
                ],
            ),
            expect_equal(
                "codegen_record_error accepts an explicit replacement contract",
                codegen_record_error(codegen_record("//gen:a", "rust", [codegen_entry("a", "b", "", "out/a.rs", "a")])),
                "",
            ),
            expect_equal(
                "codegen_record_error rejects bad replacement contracts",
                [
                    codegen_record_error(codegen_record("//gen:a", "rust", [codegen_entry("a", "b", "", "", "a")])),
                    codegen_record_error(codegen_record("//gen:a", "rust", [codegen_entry("a", "b", "", "out/a.rs", "b")])),
                ],
                [
                    "invalid codegen record '//gen:a': invalid codegen replaces 'a': needs a non-empty exec path binding the replacing artifact",
                    "invalid codegen record '//gen:a': invalid codegen replaces 'b': must equal logical path 'a'",
                ],
            ),
            expect_equal(
                "codegen_record_error rejects within-record duplicate paths",
                codegen_record_error(codegen_record("//gen:a", "rust", [codegen_entry("a", "b"), codegen_entry("a", "c")])),
                "invalid codegen record '//gen:a': duplicate logical path 'a'",
            ),
            expect_equal(
                "codegen_conflict_error accepts disjoint records",
                codegen_conflict_error([_record_a(), _record_b()]),
                "",
            ),
            expect_equal(
                "codegen_conflict_error merges identical duplicates silently",
                codegen_conflict_error([_record_a(), _record_a()]),
                "",
            ),
            expect_equal(
                "codegen_conflict_error accepts one generated file from two producers",
                codegen_conflict_error([
                    codegen_record("//gen:a", "rust", [codegen_entry("a", "b", "", "out/a.rs")]),
                    codegen_record("//gen:b", "rust", [codegen_entry("a", "b", "", "out/a.rs")]),
                ]),
                "",
            ),
            expect_equal(
                "codegen_conflict_error fails cross-producer collisions",
                codegen_conflict_error([
                    _record_a(),
                    codegen_record("//gen:evil", "rust", [codegen_entry("src/alpha.rs", "src", "alpha")]),
                ]),
                "codegen path conflict: logical path 'src/alpha.rs' claimed by //gen:alpha, //gen:evil",
            ),
            expect_equal(
                "codegen_conflict_error fails divergent roots from one producer",
                codegen_conflict_error([
                    _record_a(),
                    codegen_record("//gen:alpha", "rust", [codegen_entry("src/alpha.rs", "other", "alpha")]),
                ]),
                "codegen path conflict: logical path 'src/alpha.rs' claimed by //gen:alpha, //gen:alpha",
            ),
            expect_equal(
                "codegen_conflict_error fails divergent exec paths",
                codegen_conflict_error([
                    _record_a(),
                    codegen_record("//gen:alpha", "rust", [codegen_entry("src/alpha.rs", "src", "alpha", "out/a.rs")]),
                ]),
                "codegen path conflict: logical path 'src/alpha.rs' claimed by //gen:alpha, //gen:alpha",
            ),
            expect_equal(
                "codegen_conflict_error merges identical replacement contracts silently",
                codegen_conflict_error([
                    codegen_record("//gen:a", "rust", [codegen_entry("a", "b", "", "out/a.rs", "a")]),
                    codegen_record("//gen:a", "rust", [codegen_entry("a", "b", "", "out/a.rs", "a")]),
                ]),
                "",
            ),
            expect_equal(
                "codegen_conflict_error fails divergent replacement contracts",
                codegen_conflict_error([
                    codegen_record("//gen:a", "rust", [codegen_entry("a", "b", "", "out/a.rs")]),
                    codegen_record("//gen:a", "rust", [codegen_entry("a", "b", "", "out/a.rs", "a")]),
                ]),
                "codegen path conflict: logical path 'a' claimed by //gen:a, //gen:a",
            ),
            expect_equal(
                "codegen_merge_records groups by owner and sorts entries (snapshot)",
                [
                    (record.producer, record.language, [entry.logical_path for entry in record.entries])
                    for record in codegen_merge_records([
                        codegen_record("//gen:b", "rust", [codegen_entry("z.rs", "s"), codegen_entry("a.rs", "s")]),
                        _record_a(),
                        _record_a(),
                        codegen_record("//gen:a", "python", [codegen_entry("m.py", "s")]),
                    ])
                ],
                [
                    ("//gen:a", "python", ["m.py"]),
                    ("//gen:alpha", "rust", ["src/alpha.rs"]),
                    ("//gen:b", "rust", ["a.rs", "z.rs"]),
                ],
            ),
            expect_equal(
                "codegen_plan_fingerprint renders the normalized hash input (snapshot)",
                codegen_plan_fingerprint(codegen_merge_records([_record_b(), _record_a(), _record_a()])),
                "[{\"entries\":[{\"exec_path\":\"\",\"import_root\":\"src\",\"logical_path\":\"src/alpha.rs\",\"namespace\":\"alpha\",\"read_only\":true,\"replaces\":\"\"}],\"language\":\"rust\",\"producer\":\"//gen:alpha\"}," +
                "{\"entries\":[{\"exec_path\":\"\",\"import_root\":\"src\",\"logical_path\":\"src/beta.rs\",\"namespace\":\"beta\",\"read_only\":true,\"replaces\":\"\"}],\"language\":\"rust\",\"producer\":\"//gen:beta\"}]",
            ),
            expect_equal(
                "codegen_plan_fingerprint binds exec paths (snapshot)",
                codegen_plan_fingerprint(codegen_merge_records([codegen_record("//gen:a", "rust", [codegen_entry("a", "b", "", "out/a.rs")])])),
                "[{\"entries\":[{\"exec_path\":\"out/a.rs\",\"import_root\":\"b\",\"logical_path\":\"a\",\"namespace\":\"\",\"read_only\":true,\"replaces\":\"\"}],\"language\":\"rust\",\"producer\":\"//gen:a\"}]",
            ),
            expect_equal(
                "codegen_plan_fingerprint binds the replacement contract (snapshot)",
                codegen_plan_fingerprint(codegen_merge_records([codegen_record("//gen:a", "rust", [codegen_entry("a", "b", "", "out/a.rs", "a")])])),
                "[{\"entries\":[{\"exec_path\":\"out/a.rs\",\"import_root\":\"b\",\"logical_path\":\"a\",\"namespace\":\"\",\"read_only\":true,\"replaces\":\"a\"}],\"language\":\"rust\",\"producer\":\"//gen:a\"}]",
            ),
            expect_equal(
                "codegen_pair_error defers non-admitted pairs (message lists the registry data)",
                [
                    codegen_pair_error("protobuf", "rust") == "",
                    codegen_pair_error("graphql", "rust") == "",
                    codegen_pair_error("protobuf", "python") == "",
                ],
                [
                    True,
                    False,
                    False,
                ],
            ),
        ],
    )

def _prost_record(package):
    return (
        "{\"entries\":[{\"exec_path\":\"%s/result_proto.lib.rs\",\"import_root\":\"gen\"," +
        "\"logical_path\":\"gen/%s/result_proto.lib.rs\",\"namespace\":\"\",\"read_only\":true,\"replaces\":\"\"}]," +
        "\"language\":\"rust\",\"producer\":\"//%s:result_proto_rs\"}"
    ) % (package, package, package)

_PROST = _prost_record("core/codegen/proto")
_PROST_TWIN = _prost_record("core/codegen/proto/twin")

EXPECTED_CODEGEN_PLAN_OBSERVATIONS = """subject //core/codegen:codegen_plan_prost_subject
field files=result_proto.lib.rs,result_proto_rs.dxcodegen.pb
field fingerprint=[%s]
field label=//core/codegen/proto:result_proto_rs
field record_count=1
subject //core/codegen:codegen_plan_prost_two_packages_subject
field files=result_proto.lib.rs,result_proto.lib.rs,result_proto_rs.dxcodegen.pb,result_proto_rs.dxcodegen.pb
field fingerprint=[%s,%s]
field label=//core/codegen:codegen_prost_two_packages
field record_count=2""" % (_PROST, _PROST_TWIN, _PROST)

def _codegen_deps_fixture_impl(_ctx):
    return [DefaultInfo()]

codegen_deps_fixture = rule(
    implementation = _codegen_deps_fixture_impl,
    doc = "Fixture whose deps the codegen plan aspect walks.",
    attrs = {"deps": attr.label_list()},
)

def codegen_plan_analysis_tests(name):
    starlark_test(
        name = name,
        mode = "analysis",
        subjects = [
            ":codegen_plan_prost_subject",
            ":codegen_plan_prost_two_packages_subject",
        ],
        expected_observations = EXPECTED_CODEGEN_PLAN_OBSERVATIONS,
    )

def _one_plan_impl(env, target):
    asserts.equals(env, env.ctx.attr.producers, target[DxSubjectInfo].fields["record_count"])

_one_plan_test = target_test(
    _one_plan_impl,
    attrs = {"producers": attr.string(mandatory = True, doc = "Number of libraries that plan files.")},
)

def codegen_one_plan_test(name, libraries):
    """Checks that dx sync can project all of these libraries together."""
    codegen_deps_fixture(name = name + "_libraries", testonly = True, tags = ["manual"], deps = libraries)
    codegen_plan_subject(name = name + "_plan", testonly = True, tags = ["manual"], target = ":" + name + "_libraries")
    _one_plan_test(name = name, size = "small", producers = str(len(libraries)), target_under_test = ":" + name + "_plan")

codegen_shard_argv_test = shard_argv_test("DxCodegenShard", "codegen_shard_writer", "language")

def _shared_schema_impl(env, target):
    suffix = "/" + env.ctx.attr.output
    paths = {f.path: None for f in target[DefaultInfo].files.to_list() if f.path.endswith(suffix)}
    asserts.equals(env, 2, len(paths), "one %s per library, got %s" % (env.ctx.attr.output, paths.keys()))

codegen_shared_schema_test = target_test(
    _shared_schema_impl,
    doc = "Checks that two schema libraries of one package that own the same schema each generate it to their own path.",
    attrs = {"output": attr.string(mandatory = True, doc = "Path suffix of the file generated for the shared schema.")},
)

def _files_impl(env, target):
    asserts.equals(env, env.ctx.attr.files, sorted([f.basename for f in target[DefaultInfo].files.to_list()]))

codegen_files_test = target_test(
    _files_impl,
    doc = "Checks the names of the files a codegen rule generates.",
    attrs = {"files": attr.string_list(mandatory = True, doc = "Sorted names of the files.")},
)
