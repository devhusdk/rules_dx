#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        path::{Path, PathBuf},
    };

    fn manifest() -> PathBuf {
        let declared = env::var_os("RUNFILES_MANIFEST_FILE").map(PathBuf::from);
        let inside = ["RUNFILES_DIR", "TEST_SRCDIR"]
            .into_iter()
            .filter_map(env::var_os)
            .map(|dir| Path::new(&dir).join("MANIFEST"));
        declared
            .into_iter()
            .chain(inside)
            .find(|path| path.is_file())
            .expect("the test must have a runfiles manifest")
    }

    fn stage_repo(key: &str, root: &Path) -> PathBuf {
        let repo = key.split('/').next().expect("bash key must name its repo");
        let prefix = format!("{repo}/");
        let text = fs::read_to_string(manifest()).expect("manifest must read");
        for (entry, target) in text.lines().filter_map(|line| line.split_once(' ')) {
            if !entry.starts_with(&prefix) || target.is_empty() {
                continue;
            }
            let staged = root.join(entry);
            fs::create_dir_all(staged.parent().expect("entry must have a parent"))
                .expect("stage dir must create");
            if fs::hard_link(target, &staged).is_err() {
                let _copied = fs::copy(target, &staged)
                    .unwrap_or_else(|error| panic!("stage {entry}: {error}"));
            }
        }
        root.join(key)
    }

    fn drive_path(path: &Path) -> String {
        let text = path.to_string_lossy().replace('\\', "/");
        let (drive, rest) = text
            .split_once(':')
            .expect("TEST_TMPDIR must start with a drive");
        format!("/{}{rest}", drive.to_ascii_lowercase())
    }

    #[test]
    fn drive_path_lowercases_the_drive_and_uses_slashes() {
        assert_eq!(drive_path(Path::new(r"D:\bz\tmp")), "/d/bz/tmp");
        assert_eq!(drive_path(Path::new("C:/a/b")), "/c/a/b");
    }

    #[test]
    fn bash_staged_from_its_runfiles_alone_maps_drive_paths() {
        let key = env::var("DX_MSYS2_BASH").expect("DX_MSYS2_BASH must be set");
        let tmp = PathBuf::from(env::var("TEST_TMPDIR").expect("TEST_TMPDIR must be set"));
        let bash = stage_repo(&key, &tmp.join("staged"));
        let probe = tmp.join("probe");
        fs::create_dir_all(&probe).expect("probe dir must create");
        let posix = drive_path(&probe);
        let run = dx_testing::run(
            &bash,
            &[
                "--noprofile",
                "--norc",
                "-c",
                r#"test -d "$1""#,
                "probe",
                posix.as_str(),
            ],
            &[],
        )
        .expect("staged bash must start");
        assert!(run.status.success(), "{}", run.combined());
    }
}
