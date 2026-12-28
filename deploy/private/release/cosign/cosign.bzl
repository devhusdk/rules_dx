"""The pinned cosign binary of the host."""

load("@dx_pins_data//:dx_cosign.bzl", "DATA")
load("//core/modules:platforms.bzl", "EMULATED_BY")

visibility(["//deploy/private", "//deploy/private/release", "//tools/ci"])

COSIGN_PLATFORMS = {name[len("cosign_"):]: pin for name, pin in DATA["archives"].items()}

COSIGN_BY_PLATFORM = {platform: platform for platform in COSIGN_PLATFORMS} | {
    platform: emulated
    for platform, emulated in EMULATED_BY.items()
    if platform not in COSIGN_PLATFORMS and emulated in COSIGN_PLATFORMS
}

CosignInfo = provider(
    doc = "A pinned cosign binary and its sha256.",
    fields = {
        "file": "The cosign binary File.",
        "sha256": "The pinned sha256 of the binary.",
    },
)

def _cosign_binary_impl(ctx):
    """Pairs a pinned cosign binary with its sha256."""
    f = ctx.file.binary
    return [
        DefaultInfo(files = depset([f]), runfiles = ctx.runfiles(files = [f])),
        CosignInfo(file = f, sha256 = ctx.attr.sha256),
        platform_common.TemplateVariableInfo({"COSIGN_SHA256": ctx.attr.sha256}),
    ]

cosign_binary = rule(
    implementation = _cosign_binary_impl,
    doc = "Pairs a pinned cosign binary with its sha256.",
    attrs = {
        "binary": attr.label(
            doc = "Pinned cosign executable file provided by this target.",
            mandatory = True,
            allow_single_file = True,
        ),
        "sha256": attr.string(
            doc = "Expected sha256 digest of the pinned cosign binary.",
            mandatory = True,
        ),
    },
    provides = [CosignInfo],
)
