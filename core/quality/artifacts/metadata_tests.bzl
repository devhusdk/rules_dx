"""Load tests pinning standalone-artifact metadata."""

load("@dx_pins_data//:quality_pins_data.bzl", "quality_data")
load("//core:pins.bzl", "is_sha256")
load("//core/modules:platforms.bzl", "HOST_GLIBC_FLOOR")
load("//core/testing:defs.bzl", "expect_equal", "expect_match", "expect_true", "starlark_test")
load(":hub_render.bzl", "artifact_metadata_errors")
load(":upstream_tests.bzl", "CHECKED_TOGETHER", "pins_slice")

visibility(["//core/quality/artifacts/tests"])

TOOL_ARTIFACTS = [a for t in quality_data()["dx_quality_tools"].values() for a in t.values()]

TOOL_SOURCES = [json.decode(json.encode(s).replace("{version}", s["version"])) for s in quality_data()["dx_quality_pins"]["sources"].values()]

FROZEN_SCHEMA_KEYS = [
    "abi_floor",
    "archive",
    "checksum_source",
    "cpu",
    "delivery_class",
    "executable",
    "executable_sha256",
    "interpreter",
    "licenses",
    "linkage",
    "needed_shared_libraries",
    "os",
    "runtime_files",
    "sha256",
    "size",
    "tool",
    "upstream_version",
    "url",
]

def _release(version):
    return [int(part) for part in version.split(".")]

def _above_host_glibc(artifacts, floor):
    """Lists the artifacts that need a newer glibc than the floor."""
    return [
        "%s %s_%s needs glibc %s" % (artifact["tool"], artifact["os"], artifact["cpu"], artifact["abi_floor"]["libc"])
        for artifact in artifacts
        if artifact["abi_floor"]["libc"] and _release(artifact["abi_floor"]["libc"]) > _release(floor)
    ]

def _sample(libc):
    return {"abi_floor": {"libc": libc}, "cpu": "arm64", "os": "linux", "tool": "sample"}

def _artifact_checks(artifact):
    label = "%s %s_%s" % (artifact.get("tool", "?"), artifact.get("os", "?"), artifact.get("cpu", "?"))
    size = artifact.get("size", 0)
    return [
        expect_equal(label + " schema keys", sorted(artifact.keys()), FROZEN_SCHEMA_KEYS),
        expect_equal(label + " delivery class", artifact.get("delivery_class"), "standalone"),
        expect_true(label + " sha256 is hex", is_sha256(artifact.get("sha256"))),
        expect_true(label + " executable sha256 is hex", is_sha256(artifact.get("executable_sha256"))),
        expect_true(label + " size is positive", type(size) == "int" and size > 0),
        expect_match(label + " url carries version", str(artifact.get("url", "")), str(artifact.get("upstream_version", "?"))),
        expect_equal(label + " exe suffix", str(artifact.get("executable", "")).endswith(".exe"), artifact.get("os") == "windows"),
    ]

def _download_checks(label, version, urls, sha256):
    checks = [
        expect_true(label + " sha256 is hex", is_sha256(sha256)),
        expect_true(label + " urls present", len(urls) > 0),
    ]
    for url in urls:
        checks.append(expect_true(label + " https url", url.startswith("https://")))
        checks.append(expect_true(label + " url carries version", version in url))
    return checks

def _slice_checks(data):
    """Checks that a tool's upstream test reads its own pins and no other tool's."""
    checks = []
    for tool, pins in data["dx_quality_pins"]["tools"].items():
        files = pins_slice(data, tool)
        read = json.decode(files["pins.json"])["tools"]
        checks += [
            expect_equal(tool + " upstream pins", read[tool], pins),
            expect_equal(tool + " upstream lock", json.decode(files["tools.lock.json"])[tool], data["dx_quality_tools"][tool]),
            expect_equal(tool + " upstream tools", sorted(read), CHECKED_TOGETHER if tool in CHECKED_TOGETHER else [tool]),
        ]
    return checks

def metadata_tests(name):
    """Declare the standalone-artifact metadata test."""
    checks = [
        expect_equal("released artifacts carry valid metadata", artifact_metadata_errors(TOOL_ARTIFACTS), []),
        expect_equal("released artifacts run on the glibc in platforms/platforms.json", _above_host_glibc(TOOL_ARTIFACTS, HOST_GLIBC_FLOOR), []),
        expect_equal(
            "glibc releases compare as numbers and static tools need none",
            _above_host_glibc([_sample(None), _sample("2.4"), _sample("2.35"), _sample("2.36")], "2.35"),
            ["sample linux_arm64 needs glibc 2.36"],
        ),
    ]
    for artifact in TOOL_ARTIFACTS:
        checks += _artifact_checks(artifact)

    for source in TOOL_SOURCES:
        if source["kind"] != "duniverse":
            checks += _download_checks(source["repo"], source["version"], source["urls"], source["sha256"])
    tools = [source["tool"] for source in TOOL_SOURCES]
    checks += _slice_checks(quality_data())
    checks.append(expect_equal("source tools are unique", len(tools), len(depset(tools).to_list())))
    starlark_test(
        name = name,
        mode = "load",
        checks = checks,
    )
