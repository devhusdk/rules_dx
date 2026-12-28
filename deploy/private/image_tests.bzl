"""Unit tests for oci_image_from_binary."""

load("@bazel_skylib//lib:unittest.bzl", "asserts")
load("//core/testing:defs.bzl", "expect_equal", "starlark_test", "target_test")
load(":image.bzl", "IMAGE_RUNTIME_LAYOUT", "image_app_runfile", "image_binary_name", "image_default_main", "image_dotnet_entrypoint", "image_entrypoint", "image_program_link", "image_runtime_dest")
load(":validate_image.bzl", "image_options_error")

visibility("private")

_AMD64 = str(Label("//tools/platforms:linux_x86_64"))

_ARM64 = str(Label("//tools/platforms:linux_arm64"))

def image_unit_tests(name):
    starlark_test(
        name = name,
        mode = "unit",
        checks = [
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
                "image_default_main names the python script of a label",
                image_default_main("python", "//app:server", "other"),
                "app/server.py",
            ),
            expect_equal(
                "image_default_main uses the package for a local label",
                image_default_main("node", ":server", "app"),
                "app/server.js",
            ),
            expect_equal(
                "image_default_main reads a bare package label",
                image_default_main("python", "//app/server", ""),
                "app/server/server.py",
            ),
            expect_equal(
                "image_default_main reads a bare package node label",
                image_default_main("node", "//app/server", ""),
                "app/server/server.js",
            ),
            expect_equal(
                "image_default_main reads a root label",
                image_default_main("python", "//:server", "app"),
                "server.py",
            ),
            expect_equal(
                "image_default_main leaves dotnet to the binary",
                image_default_main("dotnet", "//app:server", "other"),
                None,
            ),
            expect_equal(
                "image_default_main leaves java alone",
                image_default_main("java", ":server", "app"),
                None,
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
                "image_options_error wants main for python",
                image_options_error(":server", "python", [_AMD64]),
                "oci_image_from_binary: base 'python' needs main, the workspace path of the entry script",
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
                "image_entrypoint runs python from the runfiles",
                image_entrypoint("python", "server", main = "app/server.py"),
                (
                    ["/usr/bin/python3", "/app/server.runfiles/_main/app/server.py"],
                    {"PYTHONPATH": "/app/server.runfiles/_main"},
                ),
            ),
            expect_equal(
                "image_options_error accepts a node base with main",
                image_options_error(":server", "node", [_AMD64], main = "app/server.js"),
                "",
            ),
            expect_equal(
                "image_options_error wants main for node",
                image_options_error(":server", "node", [_AMD64]),
                "oci_image_from_binary: base 'node' needs main, the workspace path of the entry script",
            ),
            expect_equal(
                "image_entrypoint runs node from the runfiles",
                image_entrypoint("node", "server", main = "app/server.js"),
                (["/nodejs/bin/node", "/app/server.runfiles/_main/app/server.js"], {}),
            ),
            expect_equal(
                "image_options_error leaves the dotnet assembly to the binary",
                image_options_error(":server", "dotnet", [_AMD64]),
                "",
            ),
            expect_equal(
                "image_dotnet_entrypoint runs the assembly next to the runtime config",
                image_dotnet_entrypoint("/usr/bin/dotnet", "server.dll.sh", "_main", "app/server/net10.0/Named.Server.runtimeconfig.json"),
                ["/usr/bin/dotnet", "exec", "--additionalprobingpath", "/app/server.dll.sh.runfiles", "/app/server.dll.sh.runfiles/_main/app/server/net10.0/Named.Server.dll"],
            ),
            expect_equal(
                "image_dotnet_entrypoint runs an assembly of the root package",
                image_dotnet_entrypoint("/usr/bin/dotnet", "server.dll.sh", "_main", "server/net10.0/server.runtimeconfig.json"),
                ["/usr/bin/dotnet", "exec", "--additionalprobingpath", "/app/server.dll.sh.runfiles", "/app/server.dll.sh.runfiles/_main/server/net10.0/server.dll"],
            ),
            expect_equal(
                "image_dotnet_entrypoint runs an assembly of another repository",
                image_dotnet_entrypoint("/usr/bin/dotnet", "server.dll.sh", "_main", "../tools/server/net10.0/server.runtimeconfig.json"),
                ["/usr/bin/dotnet", "exec", "--additionalprobingpath", "/app/server.dll.sh.runfiles", "/app/server.dll.sh.runfiles/tools/server/net10.0/server.dll"],
            ),
            expect_equal(
                "image_dotnet_entrypoint prefers main",
                image_dotnet_entrypoint("/usr/bin/dotnet", "server.dll.sh", "_main", "app/server/net10.0/server.runtimeconfig.json", "app/other.dll"),
                ["/usr/bin/dotnet", "exec", "--additionalprobingpath", "/app/server.dll.sh.runfiles", "/app/server.dll.sh.runfiles/_main/app/other.dll"],
            ),
            expect_equal(
                "image_dotnet_entrypoint runs main without a runtime config",
                image_dotnet_entrypoint("/usr/bin/dotnet", "server.dll.sh", "_main", main = "app/other.dll"),
                ["/usr/bin/dotnet", "exec", "--additionalprobingpath", "/app/server.dll.sh.runfiles", "/app/server.dll.sh.runfiles/_main/app/other.dll"],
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
                image_entrypoint("python", "server", main = "app/server.py", runtime = True),
                (
                    ["/opt/python/bin/python3", "/app/server.runfiles/_main/app/server.py"],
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
                image_entrypoint("node", "server", main = "app/server.js", runtime = True),
                (["/opt/node/bin/node", "/app/server.runfiles/_main/app/server.js"], {}),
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
            target_compatible_with = ["@platforms//os:linux"],
            target_under_test = "//deploy/private/image_demo:" + image,
        )
    native.test_suite(name = name, tests = tests)
