"""The dx module extension: the settings of a workspace."""

load("//core:module_tags.bzl", "root_tags")
load("//core:repo.bzl", "hub_repo")
load("//core/quality/configs/ast_grep:pack.bzl", "AST_GREP_PACKS")
load(":settings.bzl", "customized_policy", "resolve", "settings_tag_classes")
load(":workspace_repo.bzl", "dx_workspace_repo")

visibility(["//core"])

def _dx_impl(mctx):
    selection = resolve(root_tags(mctx.modules, "tools"), root_tags(mctx.modules, "settings"))
    if selection.error:
        fail(sep = ": ", *(selection.tags + [selection.error]))
    dx_workspace_repo(name = "dx_workspace", policy = json.encode(customized_policy(selection)))
    hub_repo(name = "dx_ast_grep", files = {"BUILD.bazel": "exports_files(%s)\n" % json.encode(sorted(AST_GREP_PACKS))} | AST_GREP_PACKS)
    return mctx.extension_metadata(reproducible = True)

dx = module_extension(
    implementation = _dx_impl,
    doc = "Reads the settings of the root module and creates @dx_workspace, the quality policy and root tool configs of the workspace being built; load that only through //config. Also creates @dx_ast_grep, the shipped ast-grep rule packs; Bazel tracks a file of a repository as a source file.",
    tag_classes = settings_tag_classes(),
)
