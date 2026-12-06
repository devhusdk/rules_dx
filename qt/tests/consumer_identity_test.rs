//! Checks the runtime identity recorded in the packaged Qt consumer archives.

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    #[cfg(not(windows))]
    use std::process::Command;
    use std::{env, fs};

    #[cfg(target_os = "macos")]
    use std::path::Path;

    fn archives() -> Vec<PathBuf> {
        let paths = env::var("DX_QT_ARCHIVES").expect("DX_QT_ARCHIVES must be set");
        paths
            .split_whitespace()
            .map(dx_testing::resolve_runfiles)
            .collect()
    }

    #[test]
    fn identity_records_the_os_supplied_runtime() {
        let archives = archives();
        for role in ["ledger_release", "board_release", "tasks_release"] {
            assert!(
                archives
                    .iter()
                    .any(|archive| archive.to_string_lossy().contains(role)),
                "no {role} archive in {archives:?}"
            );
        }
        let want = env::var("DX_QT_RUNTIME_RECORD").expect("DX_QT_RUNTIME_RECORD must be set");
        let guard = dx_test_scratch::scratch("qt-consumer-identity").unwrap();
        let scratch = guard.path();
        for (index, archive) in archives.iter().enumerate() {
            let dir = scratch.join(index.to_string());
            let _members = dx_deploy_tools::archive_extract(archive, &dir).expect("extract");
            let identity = fs::read_to_string(dir.join("IDENTITY.txt")).expect("IDENTITY");
            let records: Vec<&str> = identity
                .lines()
                .filter_map(|line| line.strip_prefix("runtime: "))
                .collect();
            let tasks_record = env::var("DX_QT_TASKS_RECORD")
                .ok()
                .filter(|_| archive.to_string_lossy().contains("tasks_release"));
            if let Some(record) = tasks_record {
                let mut expected: Vec<&str> = [want.as_str(), record.as_str()]
                    .into_iter()
                    .filter(|candidate| !candidate.is_empty())
                    .collect();
                expected.sort_unstable();
                let mut actual = records;
                actual.sort_unstable();
                assert_eq!(actual, expected, "{}: {identity}", archive.display());
            } else if want.is_empty() {
                assert!(records.is_empty(), "{}: {identity}", archive.display());
            } else if let Some((head, tail)) = want.split_once('*') {
                assert!(
                    records
                        .iter()
                        .any(|record| record.starts_with(head) && record.ends_with(tail)),
                    "{}: {identity}",
                    archive.display()
                );
            } else {
                assert_eq!(
                    records,
                    [want.as_str()],
                    "{}: {identity}",
                    archive.display()
                );
            }
        }
    }

    #[cfg(not(windows))]
    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "tests run local programs under the Bazel test timeout"
    )]
    fn ledger_runs_from_the_extracted_archive() {
        let archive = archives()
            .into_iter()
            .find(|path| path.to_string_lossy().contains("ledger_release"))
            .expect("ledger_release archive");
        let guard = dx_test_scratch::scratch("qt-consumer-run").unwrap();
        let scratch = guard.path();
        let dir = scratch.join("ledger");
        let _members = dx_deploy_tools::archive_extract(&archive, &dir).expect("extract");
        let core = env::var("DX_QT_CORE_MEMBER").expect("DX_QT_CORE_MEMBER must be set");
        assert!(dir.join(&core).exists(), "{core} is not staged");

        #[cfg(target_os = "macos")]
        resign(&dir);

        let out = Command::new(dir.join("ledger"))
            .args(["5", "7"])
            .env_clear()
            .current_dir(scratch)
            .output()
            .expect("run ledger");
        assert!(out.status.success(), "ledger failed: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "added 5\nadded 7\n2 entries, total 12, adler32 004c000d\n"
        );
    }

    #[cfg(target_os = "macos")]
    #[expect(
        clippy::disallowed_methods,
        reason = "tests run local programs under the Bazel test timeout"
    )]
    fn resign(dir: &Path) {
        let mut files = Vec::new();
        collect(dir, &mut files);
        for file in files {
            let mut mode = fs::metadata(&file).expect("metadata").permissions();
            std::os::unix::fs::PermissionsExt::set_mode(&mut mode, 0o755);
            fs::set_permissions(&file, mode).expect("chmod");
            let out = Command::new("codesign")
                .args(["--force", "--sign", "-"])
                .arg(&file)
                .output()
                .expect("run codesign");
            assert!(out.status.success(), "codesign {}: {out:?}", file.display());
        }
    }

    #[cfg(target_os = "macos")]
    fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).expect("read_dir").flatten() {
            let path = entry.path();
            let kind = entry.file_type().expect("file_type");
            if kind.is_dir() {
                collect(&path, files);
            } else if kind.is_file() {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                let in_framework = path.to_string_lossy().contains(".framework/Versions/");
                if name.ends_with(".dylib") || in_framework {
                    files.push(path);
                }
            }
        }
    }
}
