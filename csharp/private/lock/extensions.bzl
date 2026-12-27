"""The module extension that builds NuGet hubs."""

load("@rules_dotnet//dotnet/private/rules/nuget:nuget_repo.bzl", "nuget_archives", "nuget_hub_repo")
load("//core:pins.bzl", "create_hubs", "lock_tag")
load(":hub.bzl", "nuget_packages")

visibility(["//csharp"])

def _nuget_impl(mctx):
    declared = {}

    def create(tag):
        packages = nuget_packages(tag.name, json.decode(mctx.read(tag.lock)))
        nuget_archives(packages, declared)
        nuget_hub_repo(name = tag.name, packages = packages)
        return [tag.name]

    return create_hubs(mctx, "nuget", create)

nuget = module_extension(
    doc = "Builds one rules_dotnet NuGet hub per lock tag.",
    implementation = _nuget_impl,
    tag_classes = {"lock": lock_tag},
)
