"""Where a rule or a part of a language runs and why only there; lang.json says it for whole languages."""

load("//core/pins:dx_playwright.bzl", PLAYWRIGHT = "DATA")

visibility("//...")

LIMITS = {
    "cc_msvc": {
        "platforms": ["windows_arm64", "windows_x86_64"],
        "reason": "Microsoft cl.exe runs on and builds for Windows x86_64 and Windows arm64 only",
        "title": "MSVC",
    },
    "cuda_windows": {
        "platforms": ["windows_arm64", "windows_x86_64"],
        "reason": "nvcc compiles CUDA for Windows with Microsoft cl.exe, which runs on Windows only",
        "title": "CUDA for Windows",
    },
    "dotnet_fuzz": {
        "platforms": ["linux_arm64", "linux_x86_64", "macos_arm64"],
        "reason": "rules_dx builds the libfuzzer-dotnet driver for Linux and macOS only",
        "title": ".NET fuzzing",
    },
    "rust_browser_test": {
        "platforms": ["linux_x86_64"],
        "reason": "rules_dx runs browser tests in Firefox on Linux x86_64 only",
        "title": "rust_wasm_bindgen_test",
    },
    "rust_fuzz": {
        "platforms": ["linux_arm64", "linux_x86_64", "macos_arm64", "windows_x86_64"],
        "reason": "rules_dx links the Microsoft AddressSanitizer runtime for Windows x86_64 only",
        "title": "rust_fuzz_test",
    },
    "terraform_provider": {
        "platforms": [],
        "reason": "the Terraform lock file has no archive of the provider for this platform",
        "title": "This Terraform provider",
    },
    "typescript_playwright": {
        "platforms": sorted(PLAYWRIGHT["cells"]),
        "reason": "rules_dx has no Chromium pin for this platform",
        "title": "typescript_playwright_test",
    },
}
