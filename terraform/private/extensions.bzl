"""The terraform module extension: Terraform providers vendored with sha256 integrity."""

load("//core:hub.bzl", "render_config_settings", "render_select")
load("//core:pins.bzl", "create_hubs", "lock_tag", "read_lock")
load("//core:platform_key.bzl", "platform_constraints", "platform_name")
load("//core:repo.bzl", "hub_repo")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS")
load(":provider_repo.bzl", "provider_repo")

visibility(["//terraform", "//terraform/tests"])

PLATFORM_TARGETS = {key: platform_name(key, "go") for key in HOST_PLATFORMS}

# Why: the constraint of each provider archive's platform, for every host platform; it limits no check.
TARGETS = {PLATFORM_TARGETS[key]: platform_constraints(key) for key in HOST_PLATFORMS}

def hub_build(providers):
    """Returns the hub BUILD file aliasing each provider to its platform repository, or to a provider without files where the lock has no archive."""
    lines = [
        "load(%s, \"missing_terraform_provider\")" % repr(str(Label("//terraform/private:missing_provider.bzl"))),
        "",
        'package(default_visibility = ["//visibility:public"])',
        "",
    ]
    lines += [render_config_settings(dict(sorted(TARGETS.items()))), ""]
    for name, entry in sorted(providers.items()):
        targets = sorted(entry["repos"].items())
        missing = name + ".missing"
        actual = render_select([(":" + t, "@%s//:provider" % repo) for t, repo in targets], default = ":" + missing)
        lines.append("missing_terraform_provider(\n    name = %s,\n    source = %s,\n    version = %s,\n)\n" % (repr(missing), repr(entry["source"]), repr(entry["version"])))
        lines.append("alias(\n    name = \"%s\",\n    actual = %s,\n)\n" % (name, actual))
    return "\n".join(lines)

def provider_repos(hub, lock):
    """Returns the platform repository attributes of every package of a decoded lock, by repository name."""
    repos = {}
    for package in lock["packages"]:
        for archive in package["archives"]:
            platform = archive.get("platform")
            if platform not in PLATFORM_TARGETS:
                fail("terraform %s %s: archive for the unsupported platform %s; lock again with `dx update --apply terraform`" % (package["name"], package["version"], platform))
            target = PLATFORM_TARGETS[platform]
            repos["%s_%s_%s" % (hub, package["name"].rpartition("/")[2], target)] = {
                "sha256": archive["sha256"],
                "source": package["name"],
                "target": target,
                "urls": archive["urls"],
                "version": package["version"],
            }
    return repos

def hub_providers(hub, lock):
    """Returns the hub entries of a decoded lock: provider type to its source and repository per target."""
    providers = {}
    for package in lock["packages"]:
        kind = package["name"].rpartition("/")[2]
        if kind in providers:
            fail("terraform hub %r: %s and %s are both named %s" % (hub, providers[kind]["source"], package["name"], kind))
        repos = {}
        for archive in package["archives"]:
            target = PLATFORM_TARGETS[archive["platform"]]
            repos[target] = "%s_%s_%s" % (hub, kind, target)
        providers[kind] = {"repos": repos, "source": package["name"], "version": package["version"]}
    return providers

def _extension_impl(mctx):
    def create(tag):
        lock = read_lock(mctx, tag)
        for name, attrs in sorted(provider_repos(tag.name, lock).items()):
            provider_repo(name = name, **attrs)
        hub_repo(name = tag.name, files = {"BUILD.bazel": hub_build(hub_providers(tag.name, lock))})
        return [tag.name]

    return create_hubs(mctx, "terraform", create)

terraform = module_extension(
    doc = "Builds one hub of Terraform providers per lock tag.",
    implementation = _extension_impl,
    tag_classes = {"lock": lock_tag},
)
