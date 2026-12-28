#[cfg(test)]
mod tests {
    use dx_nested::{bazel_in, case};
    use dx_testing::must;
    use serde_json::Value;
    use std::fs;

    fn generated_repo(extension: &str, evaluations: &Value) -> Option<String> {
        let (file, name) = extension.split_once('%')?;
        let (module, _) = file.trim_start_matches('@').split_once("//")?;
        let repo = evaluations
            .as_object()?
            .values()
            .find_map(|evaluation| evaluation["generatedRepoSpecs"].as_object()?.keys().next())?;
        Some(format!("{module}+{name}+{repo}"))
    }

    #[test]
    fn every_extension_in_the_root_lock_is_up_to_date() {
        let rules = must(
            dx_testing::rules_dx_runfiles(),
            "find the rules_dx runfiles",
        );
        let text = must(
            fs::read_to_string(rules.join("MODULE.bazel.lock")),
            "read the root lock",
        );
        let lock: Value = must(serde_json::from_str(&text), "parse the root lock");
        let repos: Vec<String> = lock["moduleExtensions"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(extension, evaluations)| generated_repo(extension, evaluations))
            .collect();
        assert!(
            !repos.is_empty(),
            "the root lock names no extension repository"
        );
        let _server = case("module_lock");
        let mut args = vec!["mod", "dump_repo_mapping", "--lockfile_mode=error"];
        args.extend(repos.iter().map(String::as_str));
        let run = bazel_in(&rules, &args);
        assert!(run.status.success(), "{}", run.combined());
    }
}
