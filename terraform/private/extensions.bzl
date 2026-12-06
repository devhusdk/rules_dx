"""The terraform module extension: Terraform providers vendored with sha256 integrity."""

load("//core:fetch.bzl", "fetch_pinned")
load("//core:hub.bzl", "render_config_settings", "render_select")
load("//core:pins.bzl", "lock_problems", "lock_tag")
load("//core:repo.bzl", "hub_repo")

TARGETS = {
    "darwin_amd64": ("@platforms//os:macos", "@platforms//cpu:x86_64"),
    "darwin_arm64": ("@platforms//os:macos", "@platforms//cpu:arm64"),
    "linux_amd64": ("@platforms//os:linux", "@platforms//cpu:x86_64"),
    "linux_arm64": ("@platforms//os:linux", "@platforms//cpu:arm64"),
    "windows_amd64": ("@platforms//os:windows", "@platforms//cpu:x86_64"),
    "windows_arm64": ("@platforms//os:windows", "@platforms//cpu:arm64"),
}

PLATFORM_TARGETS = {
    "linux_x86_64": "linux_amd64",
    "linux_arm64": "linux_arm64",
    "macos_x86_64": "darwin_amd64",
    "macos_arm64": "darwin_arm64",
    "windows_x86_64": "windows_amd64",
    "windows_arm64": "windows_arm64",
}

_PROVIDER_BUILD = """load("@rules_dx//terraform:defs.bzl", "terraform_provider")

terraform_provider(
    name = "provider",
    srcs = glob(["**/*"], exclude = ["BUILD.bazel", "WORKSPACE", "REPO.bazel", "MODULE.bazel"]),
    source = {source},
    target = {target},
    version = {version},
    visibility = ["//visibility:public"],
)
"""

def _repo_impl(ctx):
    fetch_pinned(
        ctx,
        urls = ctx.attr.urls,
        sha256 = ctx.attr.sha256,
        canonical_id = " ".join(ctx.attr.urls),
        output = "%s/%s/%s" % (ctx.attr.source, ctx.attr.version, ctx.attr.target),
    )
    ctx.file("BUILD.bazel", _PROVIDER_BUILD.format(source = repr(ctx.attr.source), target = repr(ctx.attr.target), version = repr(ctx.attr.version)))
    return ctx.repo_metadata(reproducible = True)

_provider_repo = repository_rule(
    implementation = _repo_impl,
    doc = "Fetches one Terraform provider archive for one platform.",
    attrs = {
        "sha256": attr.string(mandatory = True, doc = "SHA-256 of the provider archive."),
        "source": attr.string(mandatory = True, doc = "Provider source address, e.g. hashicorp/null."),
        "target": attr.string(mandatory = True, doc = "Terraform platform the archive is for, e.g. linux_amd64."),
        "urls": attr.string_list(mandatory = True, doc = "Download URLs of the provider archive."),
        "version": attr.string(mandatory = True, doc = "Provider version."),
    },
)

def hub_build(providers):
    """Returns the hub BUILD file aliasing each provider to its platform repository."""
    lines = ['load("@rules_dx//terraform:defs.bzl", "terraform_provider")', "", 'package(default_visibility = ["//visibility:public"])', ""]
    lines += [render_config_settings({target: list(constraints) for target, constraints in sorted(TARGETS.items())}), ""]
    for name, entry in sorted(providers.items()):
        targets = sorted(entry["repos"].items())
        actual = render_select([(":" + t, "@%s//:provider" % repo) for t, repo in targets], no_match_error = "provider %s has no artifact for this execution platform" % entry["source"])
        compatible = render_select([(":" + t, []) for t, _ in targets], default = ["@platforms//:incompatible"])
        lines.append("alias(\n    name = \"%s\",\n    actual = %s,\n    target_compatible_with = %s,\n)\n" % (name, actual, compatible))
    return "\n".join(lines)

def provider_repos(hub, lock):
    """Returns the platform repository attributes of every package of a decoded lock, by repository name."""
    repos = {}
    for package in lock["packages"]:
        for archive in package["archives"]:
            platform = archive.get("platform")
            if platform not in PLATFORM_TARGETS:
                fail("terraform %s %s: archive without a platform" % (package["name"], package["version"]))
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
        providers[kind] = {"repos": repos, "source": package["name"]}
    return providers

def _extension_impl(mctx):
    direct = []
    dev = []
    seen = {}
    for module in mctx.modules:
        for tag in module.tags.lock:
            if tag.name in seen:
                fail("terraform hub %r is declared by both %s and %s" % (tag.name, seen[tag.name], module.name))
            seen[tag.name] = module.name
            lock = json.decode(mctx.read(tag.lock))
            problems = lock_problems(lock)
            if problems:
                fail("%s %s" % (tag.lock, "; ".join(problems)))
            for name, attrs in sorted(provider_repos(tag.name, lock).items()):
                _provider_repo(name = name, **attrs)
            hub_repo(name = tag.name, files = {"BUILD.bazel": hub_build(hub_providers(tag.name, lock))})
            if module.is_root:
                if mctx.is_dev_dependency(tag):
                    dev.append(tag.name)
                else:
                    direct.append(tag.name)
    return mctx.extension_metadata(
        reproducible = True,
        root_module_direct_deps = direct,
        root_module_direct_dev_deps = dev,
    )

terraform = module_extension(
    doc = "Builds one hub of Terraform providers per lock tag.",
    implementation = _extension_impl,
    tag_classes = {"lock": lock_tag},
)
