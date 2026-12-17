#[cfg(test)]
mod tests {
    use dx_nested::Case;
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;

    const RUNTIME_BUILD: &str = r#"genrule(
    name = "object",
    srcs = ["lib.c"],
    outs = ["lib.o"],
    cmd = "cat $< > $@",
)

genrule(
    name = "lib",
    srcs = [":object"],
    outs = ["lib.a"],
    cmd = "cat $< > $@",
    visibility = ["//visibility:public"],
)
"#;

    const BUILD: &str = r#"load(":runtimes_inputs.bzl", "archive_inputs")

archive_inputs(
    name = "inputs",
    archive = "llvm_runtimes",
    archives = ["@runtime//:lib"],
    layout = "layout_platforms.txt",
    out = "inputs.json",
)
"#;

    const TOOL_RULE: &str = r#"def _tool_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name)
    ctx.actions.symlink(output = out, target_file = ctx.file.binary, is_executable = True)
    return [DefaultInfo(executable = out)]

tool = rule(
    implementation = _tool_impl,
    attrs = {"binary": attr.label(allow_single_file = True)},
    executable = True,
)
"#;

    const UNRELATED: &str = "\nbazel_dep(name = \"other\", version = \"1.0\")\n\nlocal_path_override(\n    module_name = \"other\",\n    path = \"other\",\n)\n";

    fn patch(value: u8) -> String {
        format!(
            "--- a/lib.c\n+++ b/lib.c\n@@ -1 +1 @@\n-int lib(void) {{ return 1; }}\n+int lib(void) {{ return {value}; }}\n"
        )
    }

    fn key(case: &Case) -> String {
        let build = case.bazel(&[
            "build",
            "--color=no",
            "--curses=no",
            "//cli/prebuilt:inputs",
        ]);
        assert!(build.status.success(), "build:\n{}", build.combined());
        let info = case.bazel(&["info", "bazel-bin"]);
        assert!(info.status.success(), "info:\n{}", info.combined());
        let path = format!("{}/cli/prebuilt/inputs.json", info.stdout.trim());
        let text = dx_testing::must(fs::read_to_string(&path), "read inputs.json");
        let inputs = dx_testing::must(fill_pins::parse_inputs(&text), "parse inputs.json");
        dx_testing::must(
            inputs
                .get("llvm_runtimes")
                .cloned()
                .ok_or("no llvm_runtimes"),
            "find the key",
        )
    }

    #[test]
    fn an_unrelated_module_edit_keeps_the_key_and_a_patch_edit_changes_it() {
        let scratch = dx_test_scratch::tempdir("runtime");
        let mut tar = dx_archive_testing::RawTar::new();
        for (name, text) in [
            ("runtime/MODULE.bazel", "module(name = \"runtime\")\n"),
            ("runtime/BUILD.bazel", RUNTIME_BUILD),
            ("runtime/lib.c", "int lib(void) { return 1; }\n"),
        ] {
            tar.add_file(name, text.as_bytes()).unwrap();
        }
        let archive = scratch.path().join("runtime.tar");
        fs::write(&archive, tar.finish().unwrap()).unwrap();
        let module = format!(
            "module(name = \"fixture\")\n\nbazel_dep(name = \"runtime\")\n\narchive_override(\n    module_name = \"runtime\",\n    patch_strip = 1,\n    patches = [\"//:runtime.patch\"],\n    strip_prefix = \"runtime\",\n    urls = [\"file://{}\"],\n)\n",
            archive.display()
        );

        let case = dx_nested::case("runtimes_inputs");
        case.write("MODULE.bazel", &module);
        case.write("BUILD.bazel", "");
        case.write("runtime.patch", &patch(2));
        case.write(
            "cli/prebuilt/layout_platforms.txt",
            &dx_testing::read_runfiles("patches/llvm/tests/layout_platforms.txt"),
        );
        case.write(
            "cli/prebuilt/runtimes_inputs.bzl",
            &dx_testing::read_runfiles("cli/prebuilt/runtimes_inputs.bzl"),
        );
        case.write("cli/prebuilt/BUILD.bazel", BUILD);
        case.write("tools/ci/fill_pins/tool.bzl", TOOL_RULE);
        case.write(
            "tools/ci/fill_pins/BUILD.bazel",
            "load(\":tool.bzl\", \"tool\")\n\ntool(\n    name = \"prebuilt_inputs\",\n    binary = \"prebuilt_inputs.bin\",\n    visibility = [\"//cli/prebuilt:__pkg__\"],\n)\n",
        );
        let tool = case.root().join("tools/ci/fill_pins/prebuilt_inputs.bin");
        let _bytes = fs::copy(dx_testing::env_file("DX_PREBUILT_INPUTS"), &tool).unwrap();
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        case.write(
            "other/MODULE.bazel",
            "module(name = \"other\", version = \"1.0\")\n",
        );

        let before = key(&case);
        case.write("MODULE.bazel", &format!("{module}{UNRELATED}"));
        let unrelated = key(&case);
        case.write("runtime.patch", &patch(3));
        let patched = key(&case);
        drop(case);

        assert_eq!(
            unrelated, before,
            "an edit to MODULE.bazel that the runtime build does not read changed the key"
        );
        assert_ne!(
            patched, before,
            "an edit to the patch of the runtime sources left the key as it was"
        );
    }
}
