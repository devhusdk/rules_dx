"""Validators for the npm deploy rule."""

load(":validate.bzl", "NAME_CHARS", "charset_check", "https_url_check")

visibility("private")

_WANT_REGISTRY_URL = "an https:// URL (for example 'https://registry.npmjs.org')"

npm_tag_error = charset_check("npm_deploy", "dist_tag", NAME_CHARS, "a non-empty tag (for example 'latest')", "only [A-Za-z0-9._-]")

npm_package_error = charset_check("npm_deploy", "package", NAME_CHARS + "@/", "a non-empty package name (for example 'npm-demo')", "only [A-Za-z0-9@/_.-]")

npm_registry_url_error = https_url_check("npm_deploy", "registry_url", _WANT_REGISTRY_URL, _WANT_REGISTRY_URL)

def npm_access_error(package, access):
    """Validates one npm access value against the package scope."""
    if access not in ["public", "restricted"]:
        return ("npm_deploy: invalid access '" + str(access) +
                "': want 'public' or 'restricted'")
    scoped = package.startswith("@")
    if scoped and (package.count("/") != 1 or package.startswith("@/") or package.endswith("/")):
        return ("npm_deploy: invalid package '" + package +
                "': a scoped name is @scope/name")
    if not scoped and "/" in package:
        return ("npm_deploy: invalid package '" + package +
                "': only scoped names contain '/'")
    if access == "restricted" and not scoped:
        return ("npm_deploy: access 'restricted' needs a scoped package, " +
                "got unscoped '" + package + "'")
    return ""

def npm_provenance_error(access, registry_url, provenance):
    """Validates one npm provenance policy against access and registry_url."""
    if provenance not in ["required", "none"]:
        return ("npm_deploy: invalid provenance '" + str(provenance) +
                "': want 'required' or 'none'")
    if provenance == "required" and access != "public":
        return ("npm_deploy: provenance 'required' is not supported with access '" +
                access + "'; use access 'public' or provenance 'none'")
    if provenance == "required" and registry_url.removeprefix("https://").split("/")[0] != "registry.npmjs.org":
        return ("npm_deploy: provenance 'required' is not supported by registry '" +
                registry_url + "'; use https://registry.npmjs.org or provenance 'none'")
    return ""
