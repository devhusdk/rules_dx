"""The summary analyzer that dx's Dart lint and typecheck run, as one file a test can run."""

load("@rules_dart//dart:providers.bzl", "DartSummaryAnalyzerInfo")

visibility("private")

def _summary_analyzer_tool_impl(ctx):
    info = ctx.attr.analyzer[DartSummaryAnalyzerInfo]
    if not info.enabled or info.error != None:
        fail("%s: no summary analyzer: %s" % (ctx.label, info.error or "--@rules_dart//dart:analysis_summaries is off"))
    return [DefaultInfo(files = depset([info.tool.executable]))]

summary_analyzer_tool = rule(
    implementation = _summary_analyzer_tool_impl,
    doc = "The executable of `@rules_dart//dart/private:summary_analyzer`.",
    attrs = {
        "analyzer": attr.label(
            default = "@rules_dart//dart/private:summary_analyzer",
            providers = [DartSummaryAnalyzerInfo],
            doc = "The summary analyzer and its SDK summary.",
        ),
    },
)
