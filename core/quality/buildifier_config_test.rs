//! Crate root.
#[cfg(test)]
mod tests {
    use dx_testing::{env_file, env_files, path_text, run, scratch_dir, write};

    #[test]
    fn configs_have_no_unexpected_warning() {
        let buildifier = env_file("BUILDIFIER");
        let build_path = scratch_dir("buildifier_config").join("BUILD.bazel");
        write(&build_path, "load(\"//a:b.bzl\", \"c\")\n");
        let build = path_text(&build_path);
        let configs = env_files("CONFIGS");
        assert!(!configs.is_empty(), "want configs");
        for config in configs {
            let flag = format!("-config={}", path_text(&config));
            let out = run(
                &buildifier,
                &[&flag, "-mode=check", "-lint=warn", &build],
                &[],
            )
            .expect("run buildifier");
            let text = out.combined();
            assert!(
                out.status.success() || !text.contains("unexpected warning"),
                "{}: {}",
                config.display(),
                text.chars().take(400).collect::<String>()
            );
        }
    }
}
