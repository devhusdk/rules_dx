#[cfg(test)]
mod tests {
    use dx_nested_core as nested;
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::path::Path;

    const PUBLISHED: [(&str, &[&str]); 7] = [
        ("dx_acquire_raw", &["taplo-x86_64"]),
        ("dx_acquire_gzip_named", &["taplo-x86_64"]),
        ("dx_acquire_gzip_unnamed", &["taplo-aarch64"]),
        ("dx_acquire_tar", &["taplo-linux-x86_64/taplo"]),
        ("dx_acquire_tar_xz", &["taplo-linux-x86_64/taplo"]),
        (
            "dx_acquire_runtime",
            &[
                "share/root.cnf",
                "share/taplo-copy",
                "taplo-linux-x86_64/taplo",
            ],
        ),
        ("dx_acquire_zip", &["taplo.exe"]),
    ];

    fn files_under(root: &Path, dir: &Path, found: &mut BTreeSet<String>) {
        let entries = dx_testing::must(fs::read_dir(dir), "list the fetched repo");
        for entry in entries {
            let path = dx_testing::must(entry, "read a fetched repo entry").path();
            if path.is_dir() {
                files_under(root, &path, found);
            } else {
                let rel = dx_testing::must(path.strip_prefix(root), "relativize a repo file");
                let _new = found.insert(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }

    #[test]
    fn an_acquired_tool_repo_keeps_only_its_published_files() {
        let fixture = dx_testing::env_file("DX_ACQUIRE_FIXTURE_MODULE");
        let taplo = dx_testing::must(
            fs::canonicalize(dx_testing::env_file("DX_ACQUIRE_FIXTURE_TAPLO")),
            "resolve the fixtures",
        );
        let fixtures = taplo
            .parent()
            .unwrap_or_else(|| panic!("{} has no directory", taplo.display()));
        let module = dx_testing::must(fs::read_to_string(&fixture), "read the fixture module");
        let case = nested::case("acquire_fetch");
        case.write(
            "MODULE.bazel",
            &module.replace(
                "{fixtures}",
                &dx_testing::must(dx_path::uri(fixtures), "spell the fixtures as a URL"),
            ),
        );
        for source in dx_testing::env_rootpaths("DX_ACQUIRE_SOURCES") {
            let text = dx_testing::must(fs::read_to_string(source.resolve()), source.as_str());
            case.write(source.as_str(), &text);
            let package = source.parent().expect("a source inside a package");
            case.write(package.join("BUILD.bazel").as_str(), "");
        }
        let targets: Vec<String> = PUBLISHED
            .iter()
            .map(|(repo, _)| format!("@{repo}//:tool"))
            .collect();
        let mut args = vec!["build", "--repo_env=PATH="];
        args.extend(targets.iter().map(String::as_str));
        let build = case.bazel(&args);
        let base = case.bazel(&["info", "output_base"]);
        let external = Path::new(base.stdout.trim()).join("external");
        let kept: BTreeMap<&str, BTreeSet<String>> = PUBLISHED
            .iter()
            .map(|(repo, _)| {
                let dir = external.join(format!("+acquire_fixture_repo+{repo}"));
                let mut found = BTreeSet::new();
                if build.status.success() {
                    files_under(&dir, &dir, &mut found);
                }
                (*repo, found)
            })
            .collect();
        drop(case);

        assert!(build.status.success(), "build:\n{}", build.combined());
        assert!(base.status.success(), "info:\n{}", base.combined());
        for (repo, published) in PUBLISHED {
            let mut wanted: BTreeSet<String> =
                published.iter().map(|path| (*path).to_owned()).collect();
            wanted.extend(["BUILD.bazel".to_owned(), "REPO.bazel".to_owned()]);
            assert_eq!(kept.get(repo), Some(&wanted), "{repo}");
        }
    }
}
