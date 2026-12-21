#[cfg(test)]
mod tests {
    use dx_module_bazel::{ModuleFile, Value};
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

    fn parse(path: &Path) -> ModuleFile {
        let text = fs::read_to_string(path)
            .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        ModuleFile::parse_build(&text)
            .unwrap_or_else(|error| panic!("parse {}: {error}", path.display()))
    }

    fn exports_build_to_root(build: &ModuleFile) -> bool {
        build.calls_named("exports_files").any(|call| {
            let files = call.positional.first().and_then(Value::as_list);
            files.is_some_and(|files| {
                files
                    .iter()
                    .filter_map(Value::as_str_literal)
                    .any(|file| file.value == "BUILD.bazel")
            }) && call.str_list("visibility").contains(&"//:__pkg__")
        })
    }

    #[test]
    fn root_build_lists_every_package_build_it_can_see() {
        let root = dx_testing::runfiles_root();
        let root_build = parse(&root.join("BUILD.bazel"));
        let listed: Vec<&str> = root_build
            .calls_named("real_source_target")
            .flat_map(|call| call.str_list("starlark_srcs"))
            .collect();
        let mut packages = Vec::new();
        build_files(&root, "", &mut packages).expect("walk the runfiles");
        assert!(
            !packages.is_empty(),
            "no package BUILD.bazel in the runfiles"
        );
        let missing: Vec<String> = packages
            .iter()
            .filter(|package| {
                let build = parse(&root.join(package).join("BUILD.bazel"));
                exports_build_to_root(&build)
                    && build.calls_named("real_source_target").next().is_none()
                    && !listed.contains(&format!("//{package}:BUILD.bazel").as_str())
            })
            .map(|package| format!("//{package}:BUILD.bazel"))
            .collect();
        assert!(
            missing.is_empty(),
            "the root BUILD.bazel real_source_target srcs lack {missing:?}; run `dx generate --apply BUILD.bazel`"
        );
    }
}
