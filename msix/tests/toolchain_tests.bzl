"""MSIX pin, license and identity-rule coverage."""

load("//core/private/testing:build_text.bzl", "build_targets")
load("//core/private/testing:defs.bzl", "expect_contains", "expect_equal", "starlark_test")
load("//msix/private:defs.bzl", "WINDOWS_ONLY", "extra_constraints", "publisher_cn")
load("//msix/private:pins.bzl", "BUILDTOOLS_BIN", "BUILDTOOLS_URL", "BUILDTOOLS_VERSION", "LICENSE", "TOOL_ARCHES")
load("//msix/private:repos.bzl", "UNACCEPTED", "hub_build")
load("//msix/private:validate.bzl", "msix_alias_errors", "msix_application_errors", "msix_identity_errors", "msix_named_version_errors", "msix_publisher_errors", "msix_version_errors")

def _rejects(name, errors, value):
    """Checks errors holds a message that quotes the rejected value."""
    return expect_contains(name, "\n".join(errors), "'" + value + "'")

def _hub_checks():
    accepted = build_targets(hub_build(True))
    unaccepted = build_targets(hub_build(False))
    checks = [
        expect_equal("accepted hub declares one toolchain per arch", sorted(accepted), sorted(TOOL_ARCHES)),
        expect_equal("unaccepted hub declares one toolchain per arch", sorted(unaccepted), sorted(TOOL_ARCHES)),
    ]
    for arch in TOOL_ARCHES:
        tools = accepted.get(arch, struct(kwargs = {})).kwargs
        checks += [
            expect_equal(arch + " makeappx", tools.get("makeappx"), "bin/%s/%s/makeappx.exe" % (BUILDTOOLS_BIN, arch)),
            expect_equal(arch + " signtool", tools.get("signtool"), "bin/%s/%s/signtool.exe" % (BUILDTOOLS_BIN, arch)),
            expect_equal(arch + " accepted toolchain carries no error", tools.get("error"), None),
            expect_equal(arch + " unaccepted toolchain only carries the license error", unaccepted.get(arch, struct(kwargs = {})).kwargs, {"error": UNACCEPTED, "name": arch}),
        ]
    return checks + [expect_contains("unaccepted error names the license", UNACCEPTED, LICENSE)]

def _checks():
    return _hub_checks() + [
        expect_equal("build tools version is a four-part version", msix_version_errors(BUILDTOOLS_VERSION), []),
        expect_equal("build tools bin dir is the version with a zero revision", BUILDTOOLS_BIN, ".".join(BUILDTOOLS_VERSION.split(".")[:3]) + ".0"),
        expect_contains("url carries the version", BUILDTOOLS_URL, "/" + BUILDTOOLS_VERSION + "/"),
        expect_equal("windows needs the msix tools and other platforms are incompatible and unsupported", str(WINDOWS_ONLY), str(select({Label("@platforms//os:windows"): [], "//conditions:default": [Label("@platforms//:incompatible"), Label("//core/platforms:msix_unsupported")]}) + select({Label("//msix/private:windows_without_tools"): [Label("@platforms//:incompatible")], "//conditions:default": []}))),
        expect_equal("windows is not repeated", extra_constraints(["@platforms//os:windows", "//x:y"]), ["//x:y"]),
        expect_equal("good min version", msix_named_version_errors("min_version", "10.0.17763.0"), []),
        _rejects("short min version", msix_named_version_errors("min_version", "10.0"), "10.0"),
        expect_contains("bad max version names the attribute", msix_named_version_errors("max_version_tested", "10.0.x.0")[0], "max_version_tested '10.0.x.0'"),
        _rejects("markup in a version", msix_named_version_errors("min_version", '1.0.0.0"/><x a="'), '1.0.0.0"/><x a="'),
        expect_equal("good version", msix_version_errors("1.2.3.0"), []),
        expect_equal("top version", msix_version_errors("65535.0.0.65535"), []),
        _rejects("three-part version", msix_version_errors("1.2.3"), "1.2.3"),
        _rejects("large version part", msix_version_errors("1.2.3.65536"), "1.2.3.65536"),
        _rejects("text version part", msix_version_errors("1.2.x.0"), "1.2.x.0"),
        _rejects("empty version part", msix_version_errors("1..3.0"), "1..3.0"),
        expect_equal("good identity", msix_identity_errors("Contoso.App-2"), []),
        _rejects("short identity", msix_identity_errors("ab"), "ab"),
        _rejects("identity with space", msix_identity_errors("Contoso App"), "Contoso App"),
        expect_equal("good application id", msix_application_errors("App.Main2"), []),
        _rejects("digit-led application id", msix_application_errors("2App"), "2App"),
        _rejects("empty application id part", msix_application_errors("App."), "App."),
        expect_equal("good publisher", msix_publisher_errors("CN=Contoso, O=Contoso"), []),
        _rejects("publisher without CN", msix_publisher_errors("O=Contoso"), "O=Contoso"),
        expect_equal("escaped comma in CN", publisher_cn("CN=Acme\\, Inc, O=Acme"), "Acme, Inc"),
        expect_equal("quoted CN", publisher_cn('CN="Acme, Inc", O=x'), "Acme, Inc"),
        expect_equal("plain CN", publisher_cn("CN=Dx Cell, O=Dx"), "Dx Cell"),
        expect_equal("CN only", publisher_cn("CN=Solo"), "Solo"),
        expect_equal("multi-valued CN", publisher_cn("CN=A+O=B"), "A"),
        expect_equal("escaped backslash in CN", publisher_cn("CN=Back\\\\slash"), "Back\\slash"),
        expect_equal("no alias", msix_alias_errors(""), []),
        expect_equal("good alias", msix_alias_errors("contoso-app.exe"), []),
        _rejects("alias without exe", msix_alias_errors("contoso"), "contoso"),
        _rejects("alias with a path", msix_alias_errors("bin\\contoso.exe"), "bin\\contoso.exe"),
    ]

def msix_metadata_tests(name, size):
    """Declares the MSIX metadata test."""
    starlark_test(
        name = name,
        size = size,
        mode = "load",
        checks = _checks(),
    )
