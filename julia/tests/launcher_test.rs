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

    fn run_launcher(
        mode: &str,
        root: &Path,
        stack_kib: &str,
        host: &[(&str, &str)],
    ) -> dx_testing::Run {
        let envs = [&[("HOME", "/nonexistent"), ("RULES_JULIA_ENV", "")], host].concat();
        let julia = dx_testing::env_rlocation("DX_JULIA");
        let installed = julia.ancestors().nth(2).expect("installation");
        // Without this flag, each run copies the image, which has 288 MB.
        let image = format!("--sysimage={}/lib/julia/sys.so", installed.display());
        let output = format!("--output-ji={}/unused.ji", root.display());
        let writes_image: &[&str] = if mode == "heap" { &[&output] } else { &[] };
        dx_testing::run(
            Path::new("/bin/sh"),
            &[
                &[
                    "-c",
                    r#"ulimit -S -s "$1" && shift && exec "$@""#,
                    "sh",
                    stack_kib,
                    &julia.to_string_lossy(),
                    "--startup-file=no",
                    &image,
                ],
                writes_image,
                &[
                    &dx_testing::env_rlocation("DX_LAUNCHER").to_string_lossy(),
                    mode,
                    &dx_testing::env_rlocation("DX_RULES_JULIA_COMMON").to_string_lossy(),
                    &root.to_string_lossy(),
                ],
            ]
            .concat(),
            &envs,
        )
        .expect("spawn julia")
    }

    fn launcher_on(mode: &str, root: &Path, stack_kib: &str, host: &[(&str, &str)]) -> String {
        let run = run_launcher(mode, root, stack_kib, host);
        assert!(run.status.success(), "julia failed: {}", run.stderr);
        run.stdout
    }

    fn launcher(mode: &str, root: &Path) -> String {
        launcher_on(mode, root, "8192", &[])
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
        let seen = launcher("shared", &root);
        assert_eq!(seen, "true\n".repeat(5));
    }

    #[test]
    fn an_unusable_launcher_directory_fails_the_build() {
        let scratch = dx_test_scratch::tempdir("julia_launcher");
        let run = run_launcher("unusable", scratch.path(), "8192", &[]);
        assert!(!run.status.success());
        assert!(run.stderr.contains("cannot be used"), "{}", run.stderr);
    }

    #[test]
    fn a_host_without_a_writable_tmp_builds_in_its_temporary_directory() {
        let scratch = dx_test_scratch::tempdir("julia_launcher");
        let temporary = fs::canonicalize(scratch.path()).expect("real path");
        let host = temporary.to_string_lossy();
        let seen = launcher_on("temporary", scratch.path(), "8192", &[("TMPDIR", &*host)]);
        assert_eq!(seen, format!("{host}\n{host}\n"));
    }

    #[test]
    fn the_run_has_a_home_directory_in_the_launcher() {
        let scratch = dx_test_scratch::tempdir("julia_launcher");
        let seen = launcher("home", scratch.path());
        assert_eq!(seen, "true\n");
    }

    fn assert_same_on_every_host(mode: &str) {
        let scratch = dx_test_scratch::tempdir("julia_launcher");
        let temporary = scratch.path().to_string_lossy();
        let declared = [("RULES_JULIA_ENV", "DX_DECLARED"), ("DX_DECLARED", "1")];
        let seen = |stack_kib, host: &[(&str, &str)]| {
            let envs = [&declared, host].concat();
            launcher_on(mode, scratch.path(), stack_kib, &envs)
        };
        let expected = seen("8192", &[]);
        assert!(expected.starts_with("DX_DECLARED\nHOME\n"), "{expected}");
        let host = [("TMPDIR", &*temporary), ("DX_A", "1"), ("DX_B", "1")];
        assert_eq!(seen("65536", &host), expected);
    }

    #[test]
    fn the_host_does_not_move_the_heap_of_a_run_that_writes_an_image() {
        assert_same_on_every_host("heap");
    }

    #[test]
    fn the_host_does_not_move_the_libraries_or_the_stack_of_an_ordinary_run() {
        assert_same_on_every_host("ordinary");
    }

    #[test]
    fn the_launcher_copies_only_the_files_julia_opens_by_their_real_path() {
        let scratch = dx_test_scratch::tempdir("julia_launcher");
        let root = installation(scratch.path());
        let stdout = launcher("files", &root);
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
            fs::remove_dir_all(launcher).expect("remove the launcher");
        }
    }
}
