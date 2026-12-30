"""Unit tests for oci_image_from_binary."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core:failure_test.bzl", "failure_test")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test", "target_test")
load(":image.bzl", "IMAGE_RUNTIME_LAYOUT", "app_entrypoint", "image_app_entrypoint", "image_app_runfile", "image_binary_name", "image_entrypoint", "image_loads_solib", "image_main_error", "image_program_link", "image_runtime_dest", "image_sidecar_link", "oci_image_from_binary")
load(":image_checks.bzl", "image_owner_tags")
load(":validate_image.bzl", "image_options_error")

visibility("private")

_AMD64 = str(Label("//tools/platforms:linux_x86_64"))

_ARM64 = str(Label("//tools/platforms:linux_arm64"))

_OWNER_TAG_CASES = [
    ("no tag", [], []),
    ("no-format", ["no-format"], ["no-format"]),
    ("no-lint", ["no-lint"], ["no-lint"]),
    ("no-lint-<tool>", ["no-lint-typos"], ["dx:no-lint-typos"]),
    ("no-typecheck", ["no-typecheck"], ["no-typecheck"]),
    ("all three", ["no-typecheck", "no-format", "no-lint"], ["no-format", "no-lint", "no-typecheck"]),
    ("a tag of the user", ["gpu", "no-lint"], ["gpu", "no-lint"]),
]

def image_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
            expect_equal(
                "image_owner_tags with " + what,
                sorted(image_owner_tags("image", tags + ["dx-has-checks"])),
                sorted(["dx-has-checks", "dx-public-image", "manual"] + want),
            )
            for what, tags, want in _OWNER_TAG_CASES
        ] + [
            expect_equal(
                "image_loads_solib finds a shared library of the solib folder",
                image_loads_solib(["app/hello", "_solib_k8/_U_S_Sapp/libgreet.so"]),
                True,
            ),
            expect_equal(
                "image_loads_solib ignores a shared library outside it and another file inside it",
                image_loads_solib(["app/libgreet.so", "_solib_k8/_U_S_Sapp/libgreet.params"]),
                False,
            ),
            expect_equal(
                "image_program_link links a runfile of the main repository",
                image_program_link("hello", "_main", "app/hello_upstream", "hello"),
                ("hello.runfiles/_main/app/hello_upstream", "../../../hello"),
            ),
            expect_equal(
                "image_program_link links a runfile of another repository",
                image_program_link("hello", "_main", "../tools/hello", "hello"),
                ("hello.runfiles/tools/hello", "../../hello"),
            ),
            expect_equal(
                "image_sidecar_link links a descriptor beside the program",
                image_sidecar_link("hello", "_main", "app/hello_upstream.launch", {"app": True}),
                ("hello_upstream.launch", "hello.runfiles/_main/app/hello_upstream.launch"),
            ),
            expect_equal(
                "image_sidecar_link ignores a descriptor of another program",
                image_sidecar_link("hello", "_main", "app/other.launch", {"app": True}),
                None,
            ),
            expect_equal(
                "image_sidecar_link ignores a file of the same name in another directory",
                image_sidecar_link("hello", "_main", "lib/hello.luaentry", {"app": True}),
                None,
            ),
            expect_equal(
                "image_binary_name reads the target name",
                image_binary_name("//app:server"),
                "server",
            ),
            expect_equal(
                "image_binary_name reads a bare package label",
                image_binary_name("//app/server"),
                "server",
            ),
            expect_equal(
                "image_binary_name reads a local label",
                image_binary_name(":server"),
                "server",
            ),
            expect_equal(
                "image_options_error accepts the defaults",
                image_options_error(":server", None, [_AMD64]),
                "",
            ),
            expect_equal(
                "image_options_error accepts two platforms",
                image_options_error(":server", "cc", [_AMD64, _ARM64]),
                "",
            ),
            expect_equal(
                "image_options_error rejects an unknown base",
                image_options_error(":server", "alpine", [_AMD64]),
                "oci_image_from_binary: invalid base 'alpine': want one of cc, dotnet, java, node, python, static",
            ),
            expect_equal(
                "image_options_error rejects an empty platform list",
                image_options_error(":server", "static", []),
                "oci_image_from_binary: want at least one platform, one of linux_arm64, linux_arm64_musl, linux_x86_64, linux_x86_64_musl",
            ),
            expect_equal(
                "image_options_error rejects an unknown platform",
                image_options_error(":server", "static", ["//other:windows"]),
                "oci_image_from_binary: invalid platform '//other:windows': want one of linux_arm64, linux_arm64_musl, linux_x86_64, linux_x86_64_musl",
            ),
            expect_equal(
                "image_options_error rejects two platforms of one architecture",
                image_options_error(":server", "static", [_AMD64, _AMD64 + "_musl"]),
                "oci_image_from_binary: want one platform per architecture, got " + _AMD64 + ", " + _AMD64 + "_musl",
            ),
            expect_equal(
                "image_options_error accepts a python base with main",
                image_options_error(":server", "python", [_AMD64], main = "app/server.py"),
                "",
            ),
            expect_equal(
                "image_options_error accepts a java base with main_class",
                image_options_error(":server", "java", [_AMD64], main_class = "app.Server"),
                "",
            ),
            expect_equal(
                "image_options_error leaves java main_class to the binary",
                image_options_error(":server", "java", [_AMD64]),
                "",
            ),
            expect_equal(
                "image_options_error rejects main without a base",
                image_options_error(":server", None, [_AMD64], main = "server.py"),
                "oci_image_from_binary: main and main_class only apply to the python, java, node and dotnet bases",
            ),
            expect_equal(
                "image_options_error rejects main on a static base",
                image_options_error(":server", "static", [_AMD64], main = "server.py"),
                "oci_image_from_binary: main and main_class only apply to the python, java, node and dotnet bases",
            ),
            expect_equal(
                "image_entrypoint runs a binary from /app",
                image_entrypoint("static", "server"),
                (["/app/server"], {}),
            ),
            expect_equal(
                "image_options_error accepts a node base with main",
                image_options_error(":server", "node", [_AMD64], main = "app/server.js"),
                "",
            ),
            expect_equal(
                "image_options_error leaves the main file to the binary",
                image_options_error(":server", "python", [_AMD64]),
                "",
            ),
            expect_equal(
                "image_entrypoint runs the base's python",
                image_entrypoint("python", "server"),
                (["/usr/bin/python3"], {"PYTHONPATH": "/app/server.runfiles/_main"}),
            ),
            expect_equal(
                "image_entrypoint runs the base's node",
                image_entrypoint("node", "server"),
                (["/nodejs/bin/node"], {}),
            ),
            expect_equal(
                "image_app_entrypoint runs a script from the runfiles",
                image_app_entrypoint("python", "/usr/bin/python3", "server", "_main", "app/main.py"),
                ["/usr/bin/python3", "/app/server.runfiles/_main/app/main.py"],
            ),
            expect_equal(
                "image_app_entrypoint runs a script of another repository",
                image_app_entrypoint("node", "/nodejs/bin/node", "server", "_main", "../tools/app/main.js"),
                ["/nodejs/bin/node", "/app/server.runfiles/tools/app/main.js"],
            ),
            expect_equal(
                "image_app_entrypoint gives dotnet the runfiles to probe",
                image_app_entrypoint("dotnet", "/usr/bin/dotnet", "server.dll.sh", "_main", "app/server/net10.0/Named.Server.dll"),
                ["/usr/bin/dotnet", "exec", "--additionalprobingpath", "/app/server.dll.sh.runfiles", "/app/server.dll.sh.runfiles/_main/app/server/net10.0/Named.Server.dll"],
            ),
            expect_equal(
                "image_main_error accepts a runfile",
                image_main_error("//app:image", "//app:server", "app/main.py", {"app/main.py": True}, ["app/dist"]),
                None,
            ),
            expect_equal(
                "image_main_error accepts a path that is not normalized",
                image_main_error("//app:image", "//app:server", "./app/main.py", {"app/main.py": True}, ["app/dist"]),
                None,
            ),
            expect_equal(
                "image_main_error accepts a file in a runfiles directory",
                image_main_error("//app:image", "//app:server", "app/dist/main.js", {"app/main.py": True}, ["app/dist"]),
                None,
            ),
            expect_equal(
                "image_main_error rejects a file next to a runfiles directory",
                image_main_error("//app:image", "//app:server", "app/dist.js", {"app/main.py": True}, ["app/dist"]),
                "//app:image: app/dist.js is not in the image. Set main to the workspace path of a file in the runfiles of //app:server.",
            ),
            expect_equal(
                "image_main_error wants main when the binary names none",
                image_main_error("//app:image", "//app:server", None, {"app/main.py": True}, ["app/dist"]),
                "//app:image: cannot read the main file of //app:server. Set main to the workspace path of the file to run.",
            ),
            expect_equal(
                "image_entrypoint runs java from the jar directory",
                image_entrypoint("java", "server", main_class = "app.Server"),
                (["/usr/bin/java", "-cp", "/app/lib/*", "app.Server"], {}),
            ),
            expect_equal(
                "image_entrypoint reads the java main class from an argument file",
                image_entrypoint("java", "server"),
                (["/usr/bin/java", "-cp", "/app/lib/*", "@/app/lib/main.args"], {}),
            ),
            expect_equal(
                "image_options_error accepts extra binaries with their own names",
                image_options_error(":server", None, [_AMD64], extra_binaries = ["//worker", ":sidecar"]),
                "",
            ),
            expect_equal(
                "image_options_error rejects two binaries of one name",
                image_options_error(":server", None, [_AMD64], extra_binaries = ["//other:server"]),
                "oci_image_from_binary: :server and //other:server would both be /app/server",
            ),
            expect_equal(
                "image_options_error rejects extra binaries that are not labels",
                image_options_error(":server", None, [_AMD64], extra_binaries = [""]),
                "oci_image_from_binary: invalid extra_binaries '[\"\"]': want a list of binary target labels",
            ),
            expect_equal(
                "image_options_error rejects runtime on a static base",
                image_options_error(":server", "static", [_AMD64], runtime = True),
                "oci_image_from_binary: runtime only applies to the python, java, node and dotnet bases",
            ),
            expect_equal(
                "image_options_error accepts runtime on a java base",
                image_options_error(":server", "java", [_AMD64], runtime = True),
                "",
            ),
            expect_equal(
                "image_entrypoint runs python from the runtime layer",
                image_entrypoint("python", "server", runtime = True),
                (
                    ["/opt/python/bin/python3"],
                    {"PYTHONPATH": "/app/server.runfiles/_main"},
                ),
            ),
            expect_equal(
                "image_entrypoint runs java from the runtime layer",
                image_entrypoint("java", "server", main_class = "app.Server", runtime = True),
                (["/opt/java/bin/java", "-cp", "/app/lib/*", "app.Server"], {}),
            ),
            expect_equal(
                "image_entrypoint runs node from the runtime layer",
                image_entrypoint("node", "server", runtime = True),
                (["/opt/node/bin/node"], {}),
            ),
            expect_equal(
                "image_entrypoint points dotnet at its runtime layer",
                image_entrypoint("dotnet", "server", runtime = True),
                (
                    ["/opt/dotnet/dotnet"],
                    {"DOTNET_ROOT": "/opt/dotnet", "DOTNET_SYSTEM_GLOBALIZATION_INVARIANT": "1"},
                ),
            ),
            expect_equal(
                "image_runtime_dest keeps a listed directory",
                image_runtime_dest("lib/modules", {"include": ["lib/"], "strip": ""}, "/opt/java"),
                "/opt/java/lib/modules",
            ),
            expect_equal(
                "image_runtime_dest drops unlisted files",
                image_runtime_dest("jmods/java.base.jmod", {"include": ["lib/"], "strip": ""}, "/opt/java"),
                None,
            ),
            expect_equal(
                "image_runtime_dest strips the node prefix",
                image_runtime_dest("bin/nodejs/bin/node", {"include": ["bin/"], "strip": "bin/nodejs/"}, "/opt/node"),
                "/opt/node/bin/node",
            ),
            expect_equal(
                "image_runtime_dest drops listed prefixes",
                image_runtime_dest("lib/libpython3.12.so", {"drop": ["lib/libpython"], "include": ["lib/"], "strip": ""}, "/opt/python"),
                None,
            ),
            expect_equal(
                "image_runtime_dest matches a file exactly",
                image_runtime_dest("dotnet", {"include": ["dotnet"], "strip": ""}, "/opt/dotnet"),
                "/opt/dotnet/dotnet",
            ),
            expect_equal(
                "the java runtime layer keeps the class modules",
                image_runtime_dest("lib/modules", IMAGE_RUNTIME_LAYOUT["java"], "/opt/java"),
                "/opt/java/lib/modules",
            ),
            expect_equal(
                "the java runtime layer leaves out the JDK sources",
                image_runtime_dest("lib/src.zip", IMAGE_RUNTIME_LAYOUT["java"], "/opt/java"),
                None,
            ),
            expect_equal(
                "image_app_runfile leaves out the managed runtime repository",
                image_app_runfile("../+python+python_x86_64_unknown_linux_gnu/bin/python3", "+python+python_x86_64_unknown_linux_gnu"),
                False,
            ),
            expect_equal(
                "image_app_runfile keeps a repository that only shares the runtime's name prefix",
                image_app_runfile("../+python+python_x86_64_unknown_linux_gnu_extra/x.py", "+python+python_x86_64_unknown_linux_gnu"),
                True,
            ),
            expect_equal(
                "image_app_runfile keeps the main repository",
                image_app_runfile("app/server.py", "+python+python_x86_64_unknown_linux_gnu"),
                True,
            ),
            expect_equal(
                "image_app_runfile keeps everything without a runtime repository",
                image_app_runfile("../+python+python_x86_64_unknown_linux_gnu/bin/python3", ""),
                True,
            ),
        ],
    )

def image_propagation_tests(name):
    """Checks that every target of an image gets its tags, testonly and target_compatible_with."""
    subject = name + "_subject"
    oci_image_from_binary(
        name = subject,
        base = "python",
        binary = "//deploy/private/image_demo:hello_py",
        extra_binaries = ["//deploy/private/image_demo:hello_rs"],
        runtime = True,
        tags = ["manual"],
        # Why: incompatible on purpose, to assert the attribute reaches the generated target.
        target_compatible_with = ["@platforms//:incompatible"],
        testonly = True,
    )
    oci_image_from_binary(
        name = subject + "_jars",
        base = "java",
        binary = "//deploy/private/image_demo:hello_java",
        tags = ["manual"],
        # Why: incompatible on purpose, to assert the attribute reaches the generated target.
        target_compatible_with = ["@platforms//:incompatible"],
        testonly = True,
    )
    incompatible = str(Label("@platforms//:incompatible"))
    starlark_test(
        name = name,
        size = "small",
        mode = "unit",
        checks = [expect_equal(
            "targets without the manual tag, testonly or target_compatible_with",
            sorted([
                target
                for target, rule in native.existing_rules().items()
                if target.startswith(subject) and "owner_compatible_with" not in rule and ("manual" not in rule["tags"] or not rule.get("testonly") or incompatible not in [str(label) for label in rule.get("target_compatible_with") or []])
            ]),
            [],
        )],
    )

def _base_checked_test_impl(env, target):
    outputs = target[OutputGroupInfo]._validation.to_list()
    asserts.true(
        env,
        env.ctx.attr.stamp in [output.basename for output in outputs],
        "building the image must check its base, got " + str(outputs),
    )

_base_checked_test = target_test(
    _base_checked_test_impl,
    attrs = {"stamp": attr.string(doc = "Name of the base check's output.", mandatory = True)},
)

def image_base_tests(name):
    """Checks that building an image with an explicit base runs the base check."""
    tests = []
    for image, stamp in {
        "image_cc": "image_cc_base.ok",
        "image_java_runtime": "image_java_runtime_base.ok",
        "image_py": "image_py_base.ok",
    }.items():
        tests.append(name + "_" + image)
        _base_checked_test(
            name = tests[-1],
            size = "small",
            stamp = stamp,
            target_under_test = "//deploy/private/image_demo:" + image,
        )
    native.test_suite(name = name, tests = tests)

def image_missing_main_tests(name):
    """Declares the entrypoint of an image whose main is not a runfile of its binary and the test that expects it to fail."""
    app_entrypoint(
        name = name + "_entrypoint",
        base = "python",
        binary = "//deploy/private/image_demo:image_py_binary",
        image = "//app:image",
        main = "hello.py",
        program = "/usr/bin/python3",
        tags = ["manual"],
    )
    failure_test(
        name = name,
        size = "small",
        target = ":" + name + "_entrypoint",
        expected_failure_substring = "//app:image: hello.py is not in the image. Set main to the workspace path of a file in the runfiles of //deploy/private/image_demo:hello_py.",
    )
