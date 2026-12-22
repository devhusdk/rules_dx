"""Shared repository rule that writes rendered files into a repository that downloads nothing."""

visibility(["//android/...", "//ansible/...", "//appimage/...", "//apple/...", "//bicep/...", "//cc/...", "//cli/...", "//core/...", "//cuda/...", "//d/...", "//elixir/...", "//erlang/...", "//fortran/...", "//gazelle/...", "//haskell/...", "//java/...", "//julia/...", "//msix/...", "//ocaml/...", "//perl/...", "//php/...", "//python/...", "//qt/...", "//ruby/...", "//rust/...", "//swift/...", "//terraform/...", "//tools/...", "//typescript/..."])

def _write_files(rctx):
    rctx.file("REPO.bazel", "")
    for path, content in rctx.attr.files.items():
        rctx.file(path, content)

def _hub_repo_impl(rctx):
    _write_files(rctx)
    return rctx.repo_metadata(reproducible = False)

hub_repo = repository_rule(
    implementation = _hub_repo_impl,
    doc = "Writes rendered files into a repository that downloads nothing; not cached, because extensions and repository rules read hubs while they fetch.",
    attrs = {
        "files": attr.string_dict(doc = "Repository path to file content."),
    },
)
