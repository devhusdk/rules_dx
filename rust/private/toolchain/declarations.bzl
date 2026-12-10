"""Renders the load-free toolchain() targets that register the @dx_rust_toolchains, prost and wasm_bindgen toolchains."""

load("//core:toolchain_hub.bzl", "toolchain_target")
load("//core/modules:platforms.bzl", "HOST_PLATFORMS", "PLATFORMS")
load("//core/modules:versions.bzl", "RUSTFMT_VERSION", "RUST_VERSION")

visibility(["//cli/prebuilt/...", "//rust/..."])

_STABLE = str(Label("@rules_rust//rust/toolchain/channel:stable"))

_TOOLCHAINS_ON = str(Label("//config:toolchains_on"))

_RUST_TARGETS = [
    ("non_bpf", "", False),
    ("non_bpf", "", True),
    ("bpf", "_bpf", False),
    ("uefi", "_uefi", False),
    ("uefi", "_uefi", True),
]

def _key(version):
    return version.replace(".", "_")

def _hub(package, name):
    return str(Label("@dx_rust_toolchains//{}:{}".format(package, name)))

def _type(label):
    return str(Label("@rules_rust//" + label))

def _platform_toolchains(platform):
    system_arch = PLATFORMS[platform]["names"]["release"]
    exec_compatible_with = [str(Label(c)) for c in PLATFORMS[platform]["constraints"]]
    rustc = "default_{}_{}".format(system_arch, _key(RUST_VERSION))
    rustc_settings = [_hub("rustc", "default_target_triples"), _STABLE, _TOOLCHAINS_ON]
    rustfmt = "{}_{}_rustfmt".format(system_arch, _key(RUSTFMT_VERSION))
    rust_analyzer = "{}_{}_rust_analyzer".format(system_arch, _key(RUST_VERSION))
    parts = [
        toolchain_target(
            name = rustc + "_cargo",
            exec_compatible_with = exec_compatible_with,
            target_settings = rustc_settings,
            toolchain = _hub("rustc", rustc + "_cargo_toolchain"),
            toolchain_type = _type("cargo:toolchain_type"),
        ),
        toolchain_target(
            name = "{}_rustfmt_{}".format(system_arch, _key(RUSTFMT_VERSION)),
            exec_compatible_with = exec_compatible_with,
            target_settings = [_STABLE, _TOOLCHAINS_ON],
            toolchain = _hub("rustfmt", rustfmt + "_toolchain"),
            toolchain_type = _type("rust/rustfmt:toolchain_type"),
        ),
        toolchain_target(
            name = "{}_rust_analyzer_{}".format(system_arch, _key(RUST_VERSION)),
            exec_compatible_with = exec_compatible_with,
            target_settings = [_STABLE, _TOOLCHAINS_ON],
            toolchain = _hub("rust-analyzer", rust_analyzer + "_toolchain"),
            toolchain_type = _type("rust/rust_analyzer:toolchain_type"),
        ),
    ]
    for kind, suffix, bootstrap in _RUST_TARGETS:
        bootstrap_suffix = "_bootstrap" if bootstrap else ""
        parts.append(toolchain_target(
            name = "default_{}_to_{}_targets_{}{}".format(system_arch, kind, _key(RUST_VERSION), bootstrap_suffix),
            exec_compatible_with = exec_compatible_with,
            target_settings = rustc_settings + [
                str(Label("@rules_rs//rs/toolchains:{}_targets".format(kind))),
                _type("rust/private:" + ("bootstrapping" if bootstrap else "bootstrapped")),
            ],
            toolchain = _hub("rustc", rustc + "_rust_toolchain" + suffix + bootstrap_suffix),
            toolchain_type = _type("rust:toolchain_type"),
        ))
    return parts

def rust_toolchains_build():
    """Returns the BUILD text of every Rust toolchain() rules_dx registers."""
    parts = [part for platform in HOST_PLATFORMS for part in _platform_toolchains(platform)]
    parts.append(toolchain_target(
        name = "default_prost",
        toolchain = str(Label("@rules_rs//rs/private/prost:default_prost_toolchain_impl")),
        toolchain_type = _type("extensions/prost:toolchain_type"),
    ))
    parts.append(toolchain_target(
        name = "default_wasm_bindgen",
        toolchain = str(Label("//rust/private/toolchain:default_wasm_bindgen_impl")),
        toolchain_type = _type("extensions/wasm_bindgen:toolchain_type"),
    ))
    return "\n".join(parts)
