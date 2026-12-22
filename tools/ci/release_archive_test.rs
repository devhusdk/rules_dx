#[cfg(test)]
mod tests {
    use dx_nested::{Case, compose};
    use dx_release_tools::candidate::{
        Candidate, build_source_archive, file_url, stage_local_registry,
    };
    use std::fs;
    use std::path::Path;

    const USER_PATCHES: &str = "include(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\n";

    const SEPARATE_MODULE: &str = "e2e/";

    fn commit_checkout(rules: &Path, repo: &Path, sandbox: &Path) -> String {
        fs::create_dir_all(repo).expect("create the repository");
        dx_test_git::init_main(repo, sandbox);
        let work_tree = format!("--work-tree={}", rules.display());
        let git = |args: &[&str]| dx_test_git::git_ok(repo, sandbox, args);
        drop(git(&[&work_tree, "add", "--all"]));
        drop(git(&["commit", "--quiet", "--message=candidate"]));
        git(&["rev-parse", "HEAD"])
    }

    fn consumer(rules: &Path) -> Case {
        let case = Case::consumer_at("release_archive", rules, USER_PATCHES);
        let local = dx_testing::read(&case.root().join("MODULE.bazel"));
        let released = local.replace(&compose::local_rules_dx(rules), "");
        assert_ne!(released, local, "MODULE.bazel names no local rules_dx");
        case.write("MODULE.bazel", &released);
        let _include = dx_testing::must(
            compose::write_user_patches(case.root()),
            "write the rules_dx patches",
        );
        case
    }

    fn undeclared_packages(archive: &Path, candidate: &Candidate) -> Vec<String> {
        let prefix = format!("{}/", candidate.strip_prefix());
        dx_deploy_tools::archive_modes(archive)
            .expect("list the archive")
            .iter()
            .filter_map(|(member, _)| member.strip_prefix(&prefix))
            .filter(|path| !path.starts_with(SEPARATE_MODULE))
            .filter(|path| {
                Path::new(path)
                    .file_name()
                    .is_some_and(|name| name == "BUILD" || name == "BUILD.bazel")
            })
            .filter(|path| dx_testing::rlocation(&dx_testing::rlocation_key(path)).is_err())
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn a_consumer_loads_every_package_of_the_release_archive() {
        let rules = dx_testing::must(dx_testing::rules_dx_source(), "find rules_dx");
        let version = dx_testing::must(dx_testing::rules_dx_version(&rules), "read the version");
        let scratch = dx_test_scratch::tempdir("dx-release-archive-");
        let repo = scratch.path().join("repo");
        let commit = commit_checkout(&rules, &repo, scratch.path());
        let candidate = Candidate::new(&version, &commit).expect("candidate");
        let archive = scratch.path().join("rules_dx.tar.gz");
        let _built = build_source_archive(&repo, &candidate, &archive, &[]).expect("archive");
        let undeclared = undeclared_packages(&archive, &candidate);
        assert!(
            undeclared.is_empty(),
            "the archive ships packages that //:module_srcs lacks, so a change to them does not rerun this test; give them a module_srcs, or leave them out of the archive:\n{}",
            undeclared.join("\n")
        );
        let registry = stage_local_registry(&scratch.path().join("registry"), &candidate, &archive)
            .expect("registry");
        let loaded = consumer(&rules).bazel(&[
            "query",
            "--color=no",
            "--curses=no",
            "--keep_going",
            "--output=package",
            &format!("--registry={}", file_url(&registry)),
            "--registry=https://bcr.bazel.build",
            "@rules_dx//...",
        ]);
        assert!(loaded.status.success(), "{}", loaded.combined());
        assert!(
            !loaded.stdout.trim().is_empty(),
            "the archive has no package"
        );
    }
}
