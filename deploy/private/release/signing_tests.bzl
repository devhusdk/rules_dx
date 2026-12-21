"""Unit tests for signing selection (live successor to closed /)."""

load("//core/quality/artifacts:hub.bzl", "TOOL_PLATFORMS")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test")
load("//deploy/private/release/cosign:cosign.bzl", "COSIGN_PLATFORMS")
load(":signing.bzl", "SIGNING_BUNDLE_MEDIA_TYPE", "SIGNING_COSIGN_VERSION", "SIGNING_ISSUER", "signing_bundle_media_error", "signing_bundle_names", "signing_cosign_error", "signing_identity_error")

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
                "signing bundle media accepts the declared type",
                signing_bundle_media_error(SIGNING_BUNDLE_MEDIA_TYPE),
                "",
            ),
            expect_equal(
                "signing bundle media rejects an undeclared version",
                signing_bundle_media_error("application/vnd.dev.sigstore.bundle.v0.2+json"),
                "signing: invalid bundle media type 'application/vnd.dev.sigstore.bundle.v0.2+json': want '" + SIGNING_BUNDLE_MEDIA_TYPE + "' (Sigstore bundle v0.3)",
            ),
            expect_equal(
                "signing bundle names derive per instance",
                signing_bundle_names("release"),
                ("release.bundle", "release.attestation"),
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
