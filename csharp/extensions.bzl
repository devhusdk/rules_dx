"""Public C# module extensions."""

load("@rules_dotnet//dotnet/private/rules/nuget:nuget_repo.bzl", "nuget_archives", "nuget_hub_repo")
load("//core:pins.bzl", "create_hubs", "lock_tag")
load("//csharp/private/lock:hub.bzl", "lock_hubs")

def _nuget_impl(mctx):
    declared = {}

    def create(tag):
        hubs = lock_hubs(tag.name, json.decode(mctx.read(tag.lock)))
        for name, packages in sorted(hubs.items()):
            nuget_archives(packages, declared)
            nuget_hub_repo(name = name, packages = packages)
        return sorted(hubs)

    return create_hubs(mctx, "nuget", create)

nuget = module_extension(
    doc = "Builds one rules_dotnet NuGet hub per Paket group of each lock tag: `<name>` for main, `<name>.<group>` for the others.",
    implementation = _nuget_impl,
    tag_classes = {"lock": lock_tag},
)
