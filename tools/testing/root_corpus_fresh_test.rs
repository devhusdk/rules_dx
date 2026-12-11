#[cfg(test)]
mod tests {
    use std::fs;
    use std::io;
    use std::path::Path;

    fn build_files(dir: &Path, rel: &str, found: &mut Vec<String>) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            if fs::metadata(&path)?.is_dir() {
                build_files(&path, &format!("{rel}{name}/"), found)?;
            } else if name == "BUILD.bazel" && !rel.is_empty() {
                found.push(rel.trim_end_matches('/').to_owned());
            }
        }
        Ok(())
    }

    fn exports_build_to_root(build: &str) -> bool {
        build.split("exports_files(").skip(1).any(|chunk| {
            let call = chunk.split(")\n").next().unwrap_or("");
            call.contains("\"BUILD.bazel\"") && call.contains("\"//:__pkg__\"")
        })
    }

    #[test]
    fn root_build_lists_every_package_build_it_can_see() {
        let root = dx_testing::runfiles_root();
        let root_build = fs::read_to_string(root.join("BUILD.bazel")).expect("read BUILD.bazel");
        let mut packages = Vec::new();
        build_files(&root, "", &mut packages).expect("walk the runfiles");
        assert!(
            !packages.is_empty(),
            "no package BUILD.bazel in the runfiles"
        );
        let missing: Vec<String> = packages
            .iter()
            .filter(|package| {
                let build = fs::read_to_string(root.join(package).join("BUILD.bazel"))
                    .expect("read package BUILD.bazel");
                exports_build_to_root(&build)
                    && !build.contains("real_source_target(")
                    && !root_build.contains(&format!("\"//{package}:BUILD.bazel\""))
            })
            .map(|package| format!("//{package}:BUILD.bazel"))
            .collect();
        assert!(
            missing.is_empty(),
            "the root BUILD.bazel real_source_target srcs lack {missing:?}; run `dx generate --apply BUILD.bazel`"
        );
    }
}
