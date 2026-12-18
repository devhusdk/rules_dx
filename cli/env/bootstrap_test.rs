#[cfg(test)]
mod tests {
    use dx_path::host::host_filename;
    use dx_testing::env_file;
    use std::fs;
    use std::path::Path;

    fn install(bin: &Path, root: &Path) -> String {
        let run = dx_testing::run(bin, &["--workspace", root.to_string_lossy().as_ref()], &[])
            .expect("env install must execute");
        assert!(
            run.status.success(),
            "fresh install failed\n{}",
            run.combined()
        );
        run.combined()
    }

    fn host(name: &str) -> String {
        let doc =
            dx_testing::read_json(&env_file("DX_STAGED_METADATA")).expect("read staged metadata");
        let tool = doc
            .get("tools")
            .and_then(|tools| tools.as_array())
            .and_then(|tools| {
                tools
                    .iter()
                    .find(|tool| tool.get("bin_name").and_then(|n| n.as_str()) == Some(name))
            })
            .unwrap_or_else(|| panic!("metadata has no tool {name}"));
        tool.get("host_names")
            .and_then(|names| names.as_array())
            .and_then(|names| names.first())
            .and_then(|first| first.as_str())
            .unwrap_or_else(|| panic!("metadata has no host name for {name}"))
            .to_owned()
    }

    fn tool_count() -> usize {
        dx_testing::read_json(&env_file("DX_STAGED_METADATA"))
            .expect("read staged metadata")
            .get("tools")
            .and_then(|tools| tools.as_array())
            .map_or(0, Vec::len)
    }

    fn is_symlink(path: &Path) -> bool {
        fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
    }

    fn is_managed_leaf(path: &Path) -> bool {
        is_symlink(path) != cfg!(windows) && path.is_file()
    }

    #[test]
    fn help_exits_zero_on_stdout() {
        for flag in ["--help", "-h"] {
            let run =
                dx_testing::run(&env_file("DX_ENV_BIN"), &[flag], &[]).expect("env must execute");
            assert!(run.status.success(), "{flag} must exit zero");
            assert!(run.stdout.contains("usage: env"), "{flag}: {}", run.stdout);
            assert!(!run.stderr.contains("usage"), "{flag}: {}", run.stderr);
        }
    }

    #[test]
    fn env_bootstrap() {
        let bin = env_file("DX_ENV_BIN");
        let scratch = dx_test_scratch::tempdir("env-bootstrap-");
        let root = scratch.path().join("work space");
        fs::create_dir_all(&root).expect("work space");

        let output = install(&bin, &root);
        let count = tool_count();
        assert!(
            output.contains(&format!("installed {count} tool(s)")),
            "unexpected fresh-install output: {output}"
        );

        for tool in [
            "doctor",
            "dx",
            "quality_markdown",
            "ruff",
            "biome",
            "shellcheck",
            "clangd",
            "node",
        ] {
            assert_eq!(
                host(tool),
                host_filename(tool),
                "generated host name is not native for {tool}"
            );
            assert!(
                is_managed_leaf(&root.join(".dx/local/bin").join(host(tool))),
                "missing managed leaf: {tool}"
            );
        }
        assert!(
            root.join(".dx/local/bin/.rules_dx_managed").is_file()
                && !is_symlink(&root.join(".dx/local/bin/.rules_dx_managed")),
            "missing regular marker file"
        );
        assert!(
            !root.join(".dx/local/bin.next").exists() && !root.join(".dx/local/bin.prev").exists(),
            "staging leftovers after commit"
        );

        let doctor_bin = root.join(".dx/local/bin").join(host("doctor"));
        let doctor = dx_testing::run(&doctor_bin, &[], &[]).expect("doctor must execute");
        assert!(
            doctor.status.success(),
            "doctor failed\n{}",
            doctor.combined()
        );
        assert!(
            doctor
                .combined()
                .contains("rules_dx managed environment tool: //core/env:doctor"),
            "unexpected doctor output: {}",
            doctor.combined()
        );

        let dx_bin = root.join(".dx/local/bin").join(host("dx"));
        let dx = dx_testing::run(&dx_bin, &["--version"], &[]).expect("dx must execute");
        assert!(dx.status.success(), "dx failed\n{}", dx.combined());
        assert!(
            dx.combined().starts_with("dx "),
            "unexpected dx output: {}",
            dx.combined()
        );

        let noop = install(&bin, &root);
        assert!(
            noop.contains("already current"),
            "second run was not a noop: {noop}"
        );

        replace_and_refuse(&bin, &root, scratch.path(), count);
    }

    fn replace_and_refuse(bin: &Path, root: &Path, scratch: &Path, count: usize) {
        let staged = env_file("DX_STAGED_METADATA");
        let staged_bin = staged.parent().expect("tree dir").join("bin");
        assert!(
            staged_bin.is_dir(),
            "staged bin not found under {}",
            staged_bin.display()
        );
        let alt = scratch.join("staged-alt");
        fs::create_dir_all(&alt).expect("alt");
        dx_testing::copy_tree(&staged_bin, &alt.join("bin"));
        let mut doc = dx_testing::read_json(&staged).expect("read staged metadata");
        let tools = doc
            .get_mut("tools")
            .and_then(|tools| tools.as_array_mut())
            .expect("tools array");
        tools.retain(|tool| {
            tool.get("bin_name").and_then(|name| name.as_str()) != Some("quality_markdown")
        });
        let alt_metadata = alt.join("metadata.json");
        dx_testing::write_json(&alt_metadata, &doc).expect("write alt metadata");
        fs::remove_file(alt.join("bin").join(host("quality_markdown")))
            .expect("drop quality_markdown");

        let replace = dx_testing::run(
            bin,
            &[
                "--workspace",
                root.to_string_lossy().as_ref(),
                "--staged-bin",
                alt.join("bin").to_string_lossy().as_ref(),
                "--metadata",
                alt_metadata.to_string_lossy().as_ref(),
            ],
            &[],
        )
        .expect("env replace must execute");
        assert!(
            replace.status.success(),
            "replacement failed\n{}",
            replace.combined()
        );
        assert!(
            replace.combined().contains(&format!(
                "replaced managed tree with {} tool(s)",
                count.saturating_sub(1)
            )),
            "unexpected replacement output: {}",
            replace.combined()
        );
        assert!(
            !root
                .join(".dx/local/bin")
                .join(host("quality_markdown"))
                .exists(),
            "stale entry survived replacement"
        );
        assert!(
            is_managed_leaf(&root.join(".dx/local/bin").join(host("doctor"))),
            "surviving entry lost in replacement"
        );

        let restore = install(bin, root);
        assert!(
            restore.contains(&format!("replaced managed tree with {count} tool(s)")),
            "unexpected restore output: {restore}"
        );
        assert!(
            is_managed_leaf(&root.join(".dx/local/bin").join(host("quality_markdown"))),
            "restored entry missing"
        );

        let foreign = scratch.join("foreign");
        fs::create_dir_all(foreign.join(".dx/local/bin")).expect("foreign");
        fs::write(foreign.join(".dx/local/bin").join("stale_tool"), b"stale").expect("stale tool");
        let refused = dx_testing::run(
            bin,
            &["--workspace", foreign.to_string_lossy().as_ref()],
            &[],
        )
        .expect("env refusal must execute");
        assert!(!refused.status.success(), "foreign tree was adopted");
        assert!(
            refused.combined().contains("refusing to touch unmanaged"),
            "missing unmanaged diagnostic: {}",
            refused.combined()
        );
        assert_eq!(
            fs::read_to_string(foreign.join(".dx/local/bin").join("stale_tool"))
                .expect("read stale"),
            "stale",
            "foreign tree was modified"
        );
    }

    #[test]
    fn relative_workspace_resolves_against_build_working_directory() {
        let bin = env_file("DX_ENV_BIN");
        let scratch = dx_test_scratch::tempdir("env-relative-");
        let base = scratch.path().join("base");
        fs::create_dir_all(base.join("ws")).expect("ws");
        let base_dir = base.to_string_lossy().into_owned();

        let run = dx_testing::run(
            &bin,
            &["--workspace", "ws"],
            &[("BUILD_WORKING_DIRECTORY", base_dir.as_str())],
        )
        .expect("env relative install must execute");
        assert!(
            run.status.success(),
            "relative install failed\n{}",
            run.combined()
        );
        assert!(
            is_managed_leaf(&base.join("ws/.dx/local/bin").join(host("doctor"))),
            "install did not land under BUILD_WORKING_DIRECTORY: {}",
            run.combined()
        );
    }
}
