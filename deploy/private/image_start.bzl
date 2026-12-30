"""One test per demo image that starts its program without docker."""

load("//core:platform_key.bzl", "platform_constraints")
load("//rust:defs.bzl", "rust_test")

visibility(["//deploy/private"])

def image_start_tests(images, manual):
    """Makes image_start_<rule>_test for each rule in `images`, a dict of rule to image target and expected output."""
    for rule, (image, output) in images.items():
        label = "//deploy/private/image_demo:" + image
        rust_test(
            name = "image_start_" + rule + "_test",
            size = "small",
            allow_unsafe_code = True,
            crate = ":image_start_test_crate",
            data = [label],
            env = {
                "DX_IMAGE": "$(rootpath " + label + ")",
                "DX_IMAGE_OUTPUT": output,
            },
            tags = ["manual"] if rule in manual else [],
            # Why: uses unshare, chroot and bind mounts, and runs images built for linux_x86_64.
            target_compatible_with = platform_constraints("linux_x86_64"),
            testonly = True,
            deps = [
                "//cli/archive:dx_archive",
                "//cli/test_scratch:dx_test_scratch",
                "//tools/testing:dx_testing",
                "@dx_crates//flate2",
                "@dx_crates//libc",
                "@dx_crates//serde_json",
            ],
        )
