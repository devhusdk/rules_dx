"""Analysis test that pins the crates a Rust binary links."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("@rules_rust//rust:rust_common.bzl", "rust_common")

visibility([
    "//core/quality/exec",
    "//core/quality/tools/xml",
])

QUALITY_EXEC_CRATES = [
    "adler2",
    "allocator_api2",
    "arraydeque",
    "bitflags",
    "cfg_if",
    "crc32fast",
    "dx_archive",
    "dx_os_sys_core",
    "equivalent",
    "errno",
    "filetime",
    "flate2",
    "foldhash",
    "getrandom",
    "hashbrown",
    "indexmap",
    "itoa",
    "libc",
    "libz_sys",
    "linux_raw_sys",
    "memchr",
    "miniz_oxide",
    "quality_exec",
    "quality_manifest",
    "quality_notebook",
    "rand_core",
    "rustix",
    "ryu",
    "saphyr_parser",
    "serde",
    "serde_core",
    "serde_json",
    "simd_adler32",
    "tar",
    "thiserror",
    "thiserror_impl",
    "typed_path",
    "windows_link",
    "windows_sys",
    "xattr",
    "zip",
    "zlib_rs",
    "zmij",
]

def _crate_allowlist_impl(ctx):
    """Checks every crate the binary links is allowed and the required ones are linked."""
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    names = sorted({crate.name: None for crate in target[rust_common.dep_info].transitive_crates.to_list()}.keys())
    extra = [name for name in names if name not in ctx.attr.allowed]
    asserts.equals(env, [], extra, "{} links crates outside its allowlist".format(target.label))
    missing = [name for name in ctx.attr.required if name not in names]
    asserts.equals(env, [], missing, "{} must link these crates: {}".format(target.label, names))
    return analysistest.end(env)

crate_allowlist_test = analysistest.make(
    _crate_allowlist_impl,
    attrs = {
        "allowed": attr.string_list(mandatory = True, doc = "Crates the binary may link."),
        "required": attr.string_list(mandatory = True, doc = "Crates the binary must link, so an empty walk cannot pass."),
    },
)
