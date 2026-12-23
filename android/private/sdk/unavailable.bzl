"""Android SDK toolchain target for exec hosts without a pinned Android SDK."""

visibility("public")

def _unavailable_android_sdk_impl(_ctx):
    return [platform_common.ToolchainInfo(aapt2 = None, adb = None, android_sdk_info = None)]

unavailable_android_sdk = rule(
    implementation = _unavailable_android_sdk_impl,
    doc = "Resolves rules_android's SDK toolchain type to a ToolchainInfo without an SDK.",
)
