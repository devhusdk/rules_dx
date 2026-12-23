extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use std::fs;
    use std::path::{Path, PathBuf};

    const FILES: [&str; 7] = [
        "bin/julia",
        "lib/julia/libjulia-internal.so",
        "lib/julia/sys.so",
        "lib/libjulia.so",
        "lib/libjulia.so.1",
        "lib/libother.so",
        "share/julia/base.jl",
    ];

    fn regular_files(dir: &Path) -> BTreeSet<PathBuf> {
        let mut files = BTreeSet::new();
        for listed in fs::read_dir(dir).expect("read directory") {
            let entry = listed.expect("directory entry");
            let kind = entry.file_type().expect("file type");
            if kind.is_dir() {
                files.append(&mut regular_files(&entry.path()));
            } else if kind.is_file() {
                files.extend([entry.path()]);
            }
        }
        files
    }

    fn run_launcher(mode: &str, root: &Path, tmpdir: &Path) -> dx_testing::Run {
        dx_testing::run(
            &dx_testing::env_rlocation("DX_JULIA"),
            &[
                "--startup-file=no",
                &dx_testing::env_rlocation("DX_LAUNCHER").to_string_lossy(),
                mode,
                &dx_testing::env_rlocation("DX_RULES_JULIA_COMMON").to_string_lossy(),
                &root.to_string_lossy(),
            ],
            &[
                ("HOME", "/nonexistent"),
                ("TMPDIR", &tmpdir.to_string_lossy()),
            ],
        )
        .expect("spawn julia")
    }

    fn launcher(mode: &str, root: &Path, scratch: &Path) -> String {
        let run = run_launcher(mode, root, scratch);
        assert!(run.status.success(), "julia failed: {}", run.stderr);
        run.stdout
    }

    fn installation(scratch: &Path) -> PathBuf {
        let root = scratch.join("root");
        for file in FILES {
            let path = root.join(file);
            fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            fs::write(&path, file).expect("write");
        }
        root
    }

    #[test]
    fn two_builds_of_an_action_take_turns_with_one_launcher() {
        let scratch = dx_test_scratch::tempdir("julia_launcher");
        let root = installation(scratch.path());
        let seen = launcher("shared", &root, scratch.path());
        assert_eq!(seen, "true\n".repeat(5));
    }

    #[test]
    fn an_unusable_temporary_directory_fails_the_build() {
        let scratch = dx_test_scratch::tempdir("julia_launcher");
        let run = run_launcher("home", scratch.path(), &scratch.path().join("missing"));
        assert!(!run.status.success());
        assert!(run.stderr.contains("cannot be used"), "{}", run.stderr);
    }

    #[test]
    fn the_run_has_a_home_directory_in_the_launcher() {
        let scratch = dx_test_scratch::tempdir("julia_launcher");
        let seen = launcher("home", scratch.path(), scratch.path());
        assert_eq!(seen, "true\n");
    }

    #[test]
    fn the_launcher_copies_only_the_files_julia_opens_by_their_real_path() {
        let scratch = dx_test_scratch::tempdir("julia_launcher");
        let root = installation(scratch.path());
        let stdout = launcher("files", &root, scratch.path());
        let launchers: Vec<_> = stdout.lines().map(Path::new).collect();
        let [own_image, named_image] = *launchers else {
            panic!("expected two launchers, stdout: {stdout}");
        };
        for (launcher, image) in [
            (own_image, Some("julia/lib/julia/sys.so")),
            (named_image, None),
        ] {
            for file in FILES {
                let seen = fs::read_to_string(launcher.join("julia").join(file));
                assert_eq!(seen.ok().as_deref(), Some(file));
            }
            let copied: BTreeSet<_> = [
                "julia/bin/julia",
                "julia/lib/libjulia.so",
                "julia/lib/libjulia.so.1",
            ]
            .into_iter()
            .chain(image)
            .map(|file| launcher.join(file))
            .collect();
            assert_eq!(regular_files(launcher), copied);
        }
    }
}
