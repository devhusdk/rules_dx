"""Unit tests for signing selection (live successor to closed /)."""

load("//core/quality/artifacts:hub.bzl", "TOOL_PLATFORMS")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//deploy/private/release/cosign:cosign.bzl", "COSIGN_BY_PLATFORM", "COSIGN_PLATFORMS")
load(":signing.bzl", "SIGNING_COSIGN_VERSION", "SIGNING_ISSUER", "signing_cosign_error", "signing_identity_error")

visibility("private")

def signing_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "signing cosign pins cover exactly the tool platforms",
                sorted(COSIGN_PLATFORMS.keys()),
                sorted(TOOL_PLATFORMS),
            ),
            expect_equal(
                "signing cosign runs the x86_64 binary on windows arm64",
                COSIGN_BY_PLATFORM,
                {platform: platform for platform in TOOL_PLATFORMS} | {"windows_arm64": "windows_x86_64"},
            ),
            expect_equal(
                "signing cosign shas are 64 characters",
                [key for key, pin in COSIGN_PLATFORMS.items() if len(pin["sha256"]) != 64],
                [],
            ),
            expect_equal(
                "signing cosign shas are pairwise distinct",
                len({pin["sha256"]: True for pin in COSIGN_PLATFORMS.values()}),
                len(COSIGN_PLATFORMS),
            ),
            expect_equal(
                "signing cosign windows binary is cosign.exe",
                COSIGN_PLATFORMS["windows_x86_64"]["exe"],
                "cosign.exe",
            ),
            expect_equal(
                "signing cosign pin accepts the pinned version",
                signing_cosign_error(SIGNING_COSIGN_VERSION),
                "",
            ),
            expect_equal(
                "signing cosign pin rejects a floating version",
                signing_cosign_error(SIGNING_COSIGN_VERSION + "0"),
                "signing: invalid cosign version '" + SIGNING_COSIGN_VERSION + "0': want '" + SIGNING_COSIGN_VERSION + "' (pinned)",
            ),
            expect_equal(
                "signing identity accepts the release workflow identity",
                signing_identity_error("https://github.com/devhusdk/rules_dx/.github/workflows/release.yml@refs/tags/v1.2.3", SIGNING_ISSUER),
                "",
            ),
            expect_equal(
                "signing identity rejects an empty identity",
                signing_identity_error("", SIGNING_ISSUER),
                "signing: invalid identity '': want the owner-approved release workflow identity",
            ),
            expect_equal(
                "signing identity rejects a foreign issuer",
                signing_identity_error("https://github.com/devhusdk/rules_dx/.github/workflows/release.yml@refs/tags/v1.2.3", "https://evil.example"),
                "signing: invalid issuer 'https://evil.example': want '" + SIGNING_ISSUER + "' (Sigstore keyless via GitHub OIDC)",
            ),
        ],
    )
