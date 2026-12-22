"""json_schema and json_schemas proofs."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/quality:native_config.bzl", "DxNativeConfigInfo")
load("//core/testing:defs.bzl", "target_test")
load("//tools/testing:analysis_actions.bzl", "sole_file_write")

visibility("private")

def _schemas_config_impl(env, target):
    info = target[DxNativeConfigInfo]
    asserts.equals(env, "check_jsonschema", info.tool_id)
    asserts.equals(env, "schemas.schemas.json", info.config.basename)
    asserts.equals(
        env,
        [
            "schemas.json_schemas/core/quality/tests/json_schema/fixtures/a.schema.json",
            "schemas.json_schemas/core/quality/tests/json_schema/fixtures/common.schema.json",
            "schemas.schemas.json",
        ],
        sorted([f.short_path.removeprefix("core/quality/tests/json_schema/") for f in info.closure.to_list()]),
    )
    config = json.decode(sole_file_write(env))
    asserts.equals(
        env,
        [
            {
                "schema": "schemas.json_schemas/core/quality/tests/json_schema/fixtures/a.schema.json",
                "url": "https://example.com/a.schema.json",
            },
            {
                "schema": "schemas.json_schemas/core/quality/tests/json_schema/fixtures/common.schema.json",
                "url": "https://example.com/common.schema.json",
            },
        ],
        config["resources"],
    )

schemas_config_test = target_test(_schemas_config_impl)
