#[cfg(test)]
mod tests {
    use dx_module_bazel::ModuleFile;
    use dx_nested::Case;
    use dx_nested::compose;
    use std::collections::BTreeSet;
    use std::fmt::Write as _;

    #[test]
    fn every_copied_patch_applies_in_a_consumer() {
        let rules = dx_testing::must(
            dx_testing::rules_dx_runfiles(),
            "find the rules_dx runfiles",
        );
        let mut deps = String::new();
        for module in compose::MODULES {
            writeln!(
                deps,
                "bazel_dep(name = \"{}\", version = \"{}\")",
                module.name, module.version
            )
            .unwrap_or_default();
        }
        let case = Case::consumer_at("consumer_patches", &rules, &deps);
        let include = dx_testing::must(
            compose::write_user_patches(case.root()),
            "write the rules_dx patches",
        );
        let parsed = dx_testing::must(ModuleFile::parse(&include), "parse the patch include");
        let overridden: BTreeSet<&str> = parsed
            .calls_named("single_version_override")
            .filter_map(|call| call.str("module_name"))
            .collect();
        let expected: BTreeSet<&str> = compose::MODULES.iter().map(|module| module.name).collect();
        assert_eq!(overridden, expected, "a module has no override");

        let repos: Vec<String> = expected
            .iter()
            .map(|name| format!("--repo=@@{name}+"))
            .collect();
        let mut args = vec!["fetch", "--color=no", "--curses=no"];
        args.extend(repos.iter().map(String::as_str));
        let fetch = case.bazel(&args);
        assert!(fetch.status.success(), "{}", fetch.combined());
    }
}
