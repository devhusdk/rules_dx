#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    fn packages(root: &Path) -> Vec<String> {
        let mut found: Vec<String> = fs::read_dir(root.join("toolchains"))
            .expect("read toolchains")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        found.sort();
        found
    }

    #[test]
    fn committed_toolchains_match_the_generator() {
        let root = dx_testing::rules_dx_source().unwrap();
        let generator = dx_testing::env_rlocation("DX_LANG_PROJECTIONS");
        let out = dx_test_scratch::tempdir("toolchains");
        let langs = packages(&root);
        assert!(!langs.is_empty(), "no toolchains/<lang> package");
        let core_aspects = format!(
            "core_aspects={}",
            root.join("core/quality/core_aspects.json").display()
        );
        let platforms = format!(
            "platforms_json={}",
            root.join("platforms/platforms.json").display()
        );
        let outputs: Vec<String> = langs
            .iter()
            .map(|lang| format!("toolchains/{lang}={}", out.path().join(lang).display()))
            .collect();
        let manifests: Vec<String> = langs
            .iter()
            .map(|lang| root.join(lang).join("lang.json").display().to_string())
            .collect();
        let mut args = vec![core_aspects.as_str(), platforms.as_str()];
        args.extend(outputs.iter().map(String::as_str));
        args.push("--");
        args.extend(manifests.iter().map(String::as_str));
        let run = dx_testing::run(&generator, &args, &[]).expect("run the generator");
        assert!(run.status.success(), "{}", run.stderr);
        for lang in &langs {
            let committed =
                fs::read_to_string(root.join("toolchains").join(lang).join("BUILD.bazel"))
                    .expect("read BUILD.bazel");
            let generated = fs::read_to_string(out.path().join(lang)).expect("read generated");
            let at = committed
                .lines()
                .zip(generated.lines())
                .position(|(have, want)| have != want)
                .unwrap_or_else(|| committed.lines().count().min(generated.lines().count()));
            assert!(
                committed == generated,
                "toolchains/{lang}/BUILD.bazel differs from the generator at line {}:\n- committed: {:?}\n+ generated: {:?}\nrun `bazel run //core/modules:update_lang_projections`",
                at + 1,
                committed.lines().nth(at),
                generated.lines().nth(at)
            );
        }
    }
}
