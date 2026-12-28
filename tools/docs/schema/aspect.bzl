"""Documentation shard aspects of the schema languages dx reads itself."""

load("//api_spec/private:providers.bzl", _ApiSpecInfo = "ApiSpecInfo")
load("//capnproto/private:providers.bzl", _CapnprotoInfo = "CapnprotoInfo")
load("//core:rlocation.bzl", "repo_relative_path")
load("//core/quality:quality_tool.bzl", "helper_attr", "helper_target")
load("//core/quality:sources.bzl", "language_helper_admits")
load("//flatbuffers/private:providers.bzl", _FlatBuffersInfo = "FlatBuffersInfo")
load("//thrift/private:providers.bzl", _ThriftInfo = "ThriftInfo")
load("//tools/docs/ir:shard.bzl", "DOCS_ATTRS", "DocsShardInfo", "docs_package", "docs_rule", "docs_shard_groups", "extract_shard_action")

visibility(["//api_spec/private", "//capnproto/private", "//core/quality/testdata", "//flatbuffers/private", "//thrift/private"])

SCHEMA_DOCS_ATTRS = DOCS_ATTRS

def _spec_files(info):
    return info.roots, [file for file in info.files.to_list() if file.extension in ("json", "yaml", "yml")]

def _schema_files(info):
    return info.direct_srcs, []

def _input_flags(flag, files):
    return [(flag, "%s=%s" % (file.path, repo_relative_path(file.short_path))) for file in files]

def _schema_docs_shard(target, ctx, language, title, provider, files_of):
    if provider not in target or DocsShardInfo in target:
        return None
    schemas, reachable = files_of(target[provider])
    if not schemas:
        return None
    refs = [file for file in reachable if file not in schemas]
    flags = [("--language", language), ("--package", docs_package(ctx)), ("--root", ctx.label.package)]
    flags += _input_flags("--schema", schemas) + _input_flags("--ref", refs)
    flags += [("--generated", repo_relative_path(file.short_path)) for file in schemas if not file.is_source]
    return extract_shard_action(
        ctx,
        helper_target(ctx.attr._schema_extract).files_to_run,
        "_dx_docs/" + ctx.label.name,
        "schema_extract",
        title,
        flags,
        schemas + refs,
    )

def _docs_aspect(language, title, provider, files_of):
    def _impl(target, ctx):
        return docs_shard_groups(ctx, _schema_docs_shard(target, ctx, language, title, provider, files_of))

    return aspect(
        implementation = _impl,
        doc = "Puts the " + title + " docs shard of a target in dx_results and dx_docs_shards.",
        propagation_predicate = language_helper_admits(language),
        attrs = {"_schema_extract": helper_attr("schema_extract")},
    )

real_api_spec_docs_aspect = _docs_aspect("api_spec", "API spec", _ApiSpecInfo, _spec_files)

real_capnproto_docs_aspect = _docs_aspect("capnproto", "Cap'n Proto", _CapnprotoInfo, _schema_files)

real_flatbuffers_docs_aspect = _docs_aspect("flatbuffers", "FlatBuffers", _FlatBuffersInfo, _schema_files)

real_thrift_docs_aspect = _docs_aspect("thrift", "Thrift", _ThriftInfo, _schema_files)

api_spec_library_docs = docs_rule(real_api_spec_docs_aspect)

capnproto_library_docs = docs_rule(real_capnproto_docs_aspect)

flatbuffers_library_docs = docs_rule(real_flatbuffers_docs_aspect)

thrift_library_docs = docs_rule(real_thrift_docs_aspect)
