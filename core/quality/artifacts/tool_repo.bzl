"""The cached repository rule behind every dx_<tool>_<platform> repo.

Its load closure is only acquire.bzl, so the contents cache key moves only when acquisition changes.
"""

load("//core/quality/artifacts:acquire.bzl", "ACQUIRE_ATTRS", "acquire_tool")

visibility("private")

def _standalone_tool_repo_impl(ctx):
    acquire_tool(ctx)
    return ctx.repo_metadata(reproducible = True)

standalone_tool_repo = repository_rule(
    implementation = _standalone_tool_repo_impl,
    attrs = ACQUIRE_ATTRS,
    doc = "Fetches one standalone quality tool artifact for one platform.",
)
