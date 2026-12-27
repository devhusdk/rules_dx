"""nuget: the rules_dotnet NuGet packages of a dx lock."""

load("//core:pins.bzl", "lock_problems")

visibility(["//csharp", "//csharp/tests"])

_SOURCE = "https://api.nuget.org/v3/index.json"

def nuget_packages(hub, lock):
    """Returns the rules_dotnet nuget packages of a decoded lock."""
    problems = lock_problems(lock)
    if problems:
        fail("nuget hub %r: %s" % (hub, "; ".join(problems)))
    found = []
    for package in lock["packages"]:
        sha512 = package.get("extra", {}).get("nuget_sha512")
        if sha512 == None:
            fail("nuget hub %r: package %s %s has no extra.nuget_sha512" % (hub, package["name"], package["version"]))
        found.append({
            "id": package["name"],
            "name": package["name"],
            "sha512": sha512,
            "sources": [_SOURCE],
            "version": package["version"],
        })
    return found
