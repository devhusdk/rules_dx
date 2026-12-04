<<<<<<< HEAD
//! Deploy launchers release the archives their own runfiles name.
=======
//! Deploy launcher runfiles tests.
>>>>>>> origin/main
#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
<<<<<<< HEAD
#[cfg(test)]
mod tests {
    use core::iter;
    use std::env;
    use std::fs;
    use std::path::{self, Path, PathBuf};
    use std::process::{Command, Output};

    use dx_path::Resolver;
    use dx_testing::{env_file, env_text, resolve_runfiles, rlocation, rlocation_key};
=======

#[cfg(test)]
mod tests {
    use dx_path::Resolver;
    use dx_test_scratch::scratch;
    use dx_testing::{env_file, env_text, resolve_runfiles, rlocation, rlocation_key};
    use std::env;
    use std::fs;
    use std::iter;
    use std::path::{self, Path, PathBuf};
    use std::process::{Command, Output};
>>>>>>> origin/main

    struct Input {
        key: String,
        path: PathBuf,
    }

    fn input(name: &str) -> Input {
        let rel = env_text(name);
        Input {
            key: rlocation_key(&rel),
            path: resolve_runfiles(&rel),
        }
    }

    fn program(name: &str) -> PathBuf {
        env_file(name)
    }

    fn bytes(path: &Path) -> Vec<u8> {
        fs::read(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
    }

    fn file_name(path: &Path) -> String {
        path.file_name()
            .expect("named file")
            .to_string_lossy()
            .into_owned()
    }

<<<<<<< HEAD
    fn plant(root: &Path, key: &str, body: &[u8]) -> PathBuf {
        let path = root.join(key);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(&path, body).expect("write");
        path
=======
    fn plant(root: &Path, key: &str, body: &[u8]) {
        let path = root.join(key);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(&path, body).expect("write");
>>>>>>> origin/main
    }

    fn config_for(program_var: &str) -> PathBuf {
        let config_var = program_var.replace("_PROGRAM", "_CONFIG");
        let config = program(&config_var);
        path::absolute(&config).expect("absolute config path")
    }

    fn launch(program_var: &str, out: &Path, envs: &[(&str, &Path)]) -> Output {
<<<<<<< HEAD
        ["RUNFILES_MANIFEST_FILE", "RUNFILES_DIR", "TEST_SRCDIR"]
            .into_iter()
            .fold(
                Command::new(program(program_var))
                    .arg(out)
                    .env("DX_DEPLOY_CONFIG", config_for(program_var)),
                |command, name| command.env_remove(name),
            )
            .envs(envs.iter().copied())
            .output()
            .expect("launcher runs")
=======
        let mut command = Command::new(program(program_var));
        command.arg(out);
        command.env("DX_DEPLOY_CONFIG", config_for(program_var));
        for name in ["RUNFILES_MANIFEST_FILE", "RUNFILES_DIR", "TEST_SRCDIR"] {
            command.env_remove(name);
        }
        for &(name, value) in envs {
            command.env(name, value);
        }
        command.output().expect("launcher runs")
>>>>>>> origin/main
    }

    fn stderr(output: &Output) -> String {
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    fn released(out: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(out)
            .expect("list outdir")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    fn archive_inputs() -> [Input; 3] {
        [input("DX_APP"), input("DX_TARBALL"), input("DX_CHECKSUM")]
    }

    fn assert_released_the_real_archive(out: &Path) {
        for real in [input("DX_TARBALL"), input("DX_CHECKSUM")] {
            let copy = out.join(file_name(&real.path));
            assert_eq!(
                bytes(&copy),
                bytes(&real.path),
                "{} differs",
                copy.display()
            );
        }
    }

    fn manifest_line(key: &str, value: &Path) -> String {
<<<<<<< HEAD
        let text = value.to_string_lossy();
        if text.contains(['\n', '\\']) && !cfg!(windows) {
            let escaped = text.replace('\\', "\\b").replace('\n', "\\n");
            return format!(" {key} {escaped}\n");
        }
        format!("{key} {text}\n")
=======
        let lossy = value.to_string_lossy();
        if lossy.contains(['\n', '\\']) && !cfg!(windows) {
            let escaped = lossy.replace('\\', "\\b").replace('\n', "\\n");
            return format!(" {key} {escaped}\n");
        }
        format!("{key} {lossy}\n")
>>>>>>> origin/main
    }

    fn write_manifest(dir: &Path, entries: &[(&str, &Path)]) -> PathBuf {
        let text: String = entries
            .iter()
<<<<<<< HEAD
            .map(|entry| manifest_line(entry.0, entry.1))
=======
            .map(|&(key, value)| manifest_line(key, value))
>>>>>>> origin/main
            .collect();
        let manifest = dir.join("MANIFEST");
        fs::write(&manifest, text).expect("write manifest");
        manifest
    }

    #[test]
    fn an_archive_launcher_releases_what_its_own_runfiles_name() {
<<<<<<< HEAD
        let decoy_dir = dx_test_scratch::scratch("decoy").unwrap();
        let decoy = decoy_dir.path();
        for real in archive_inputs() {
            let _planted = plant(decoy, &real.key, b"decoy");
        }
        let out_dir = dx_test_scratch::scratch("own").unwrap();
=======
        let decoy_dir = scratch("decoy").unwrap();
        let decoy = decoy_dir.path();
        for real in archive_inputs() {
            plant(decoy, &real.key, b"decoy");
        }
        let out_dir = scratch("own").unwrap();
>>>>>>> origin/main
        let out = out_dir.path();
        let config = config_for("DX_ARCHIVE_PROGRAM");
        let run = dx_testing::run(
            &program("DX_ARCHIVE_PROGRAM"),
            &[out.to_string_lossy().as_ref()],
            &[
                ("DX_DEPLOY_CONFIG", config.to_string_lossy().as_ref()),
                ("RUNFILES_DIR", decoy.to_string_lossy().as_ref()),
                ("TEST_SRCDIR", decoy.to_string_lossy().as_ref()),
            ],
        )
        .expect("launcher runs");
        assert!(run.status.success(), "{}", run.combined());
        assert_released_the_real_archive(out);
    }

    #[test]
    fn an_archive_launcher_reads_the_tree_it_is_handed() {
<<<<<<< HEAD
        let tree_dir = dx_test_scratch::scratch("tree").unwrap();
        let tree = tree_dir.path();
        for real in archive_inputs() {
            let _planted = plant(tree, &real.key, &bytes(&real.path));
        }
        let out_dir = dx_test_scratch::scratch("tree-out").unwrap();
=======
        let tree_dir = scratch("tree").unwrap();
        let tree = tree_dir.path();
        for real in archive_inputs() {
            plant(tree, &real.key, &bytes(&real.path));
        }
        let out_dir = scratch("tree-out").unwrap();
>>>>>>> origin/main
        let out = out_dir.path();
        let run = launch("DX_ARCHIVE_PROGRAM", out, &[("RUNFILES_DIR", tree)]);
        assert!(run.status.success(), "{}", stderr(&run));
        assert_released_the_real_archive(out);

<<<<<<< HEAD
        let decoy_dir = dx_test_scratch::scratch("decoy-tree").unwrap();
        let decoy = decoy_dir.path();
        for real in archive_inputs() {
            let _planted = plant(decoy, &real.key, b"decoy");
        }
        let tarball = decoy.join(input("DX_TARBALL").key);
        let decoy_out_dir = dx_test_scratch::scratch("decoy-out").unwrap();
=======
        let decoy_dir = scratch("decoy-tree").unwrap();
        let decoy = decoy_dir.path();
        for real in archive_inputs() {
            plant(decoy, &real.key, b"decoy");
        }
        let tarball = decoy.join(input("DX_TARBALL").key);
        let decoy_out_dir = scratch("decoy-out").unwrap();
>>>>>>> origin/main
        let decoy_out = decoy_out_dir.path();
        let decoy_run = launch("DX_ARCHIVE_PROGRAM", decoy_out, &[("RUNFILES_DIR", decoy)]);
        assert!(!decoy_run.status.success(), "a decoy tree must not release");
        let text = stderr(&decoy_run);
        assert!(text.contains("checksum mismatch"), "{text}");
        assert!(
            text.contains(&tarball.display().to_string()),
            "the error names the file it read: {text}"
        );
        assert!(released(decoy_out).is_empty(), "{:?}", released(decoy_out));
    }

    #[test]
    fn an_archive_launcher_reads_escaped_manifest_entries() {
<<<<<<< HEAD
        let root_dir = dx_test_scratch::scratch("escaped").unwrap();
=======
        let root_dir = scratch("escaped").unwrap();
>>>>>>> origin/main
        let root = root_dir.path();
        let dir = if cfg!(windows) {
            root.join("dir with space")
        } else {
            root.join("dir with space\\and\nnewline")
        };
        fs::create_dir_all(&dir).expect("escaped dir");
        let mut entries = Vec::new();
        for real in archive_inputs() {
            let copy = dir.join(file_name(&real.path));
            let _copied = fs::copy(&real.path, &copy).expect("copy input");
            entries.push((real.key, copy));
        }
        let borrowed: Vec<(&str, &Path)> = entries
            .iter()
            .map(|entry| (entry.0.as_str(), entry.1.as_path()))
            .collect();
        let manifest = write_manifest(root, &borrowed);
<<<<<<< HEAD
        let out_dir = dx_test_scratch::scratch("escaped-out").unwrap();
=======
        let out_dir = scratch("escaped-out").unwrap();
>>>>>>> origin/main
        let out = out_dir.path();
        let run = launch(
            "DX_ARCHIVE_PROGRAM",
            out,
            &[("RUNFILES_MANIFEST_FILE", &manifest)],
        );
        assert!(run.status.success(), "{}", stderr(&run));
        assert_released_the_real_archive(out);
    }

    #[test]
    fn an_archive_launcher_names_a_missing_key_and_releases_nothing() {
        let [app, tarball, checksum] = archive_inputs();
<<<<<<< HEAD
        let root_dir = dx_test_scratch::scratch("missing").unwrap();
=======
        let root_dir = scratch("missing").unwrap();
>>>>>>> origin/main
        let root = root_dir.path();
        let manifest = write_manifest(
            root,
            &[
                (app.key.as_str(), app.path.as_path()),
                (tarball.key.as_str(), tarball.path.as_path()),
            ],
        );
<<<<<<< HEAD
        let out_dir = dx_test_scratch::scratch("missing-out").unwrap();
=======
        let out_dir = scratch("missing-out").unwrap();
>>>>>>> origin/main
        let out = out_dir.path();
        let run = launch(
            "DX_ARCHIVE_PROGRAM",
            out,
            &[("RUNFILES_MANIFEST_FILE", &manifest)],
        );
        assert_eq!(run.status.code(), Some(1_i32));
        let text = stderr(&run);
        assert!(text.contains(&checksum.key), "{text}");
        assert!(released(out).is_empty(), "{:?}", released(out));
    }

    fn fake_gh(dir: &Path, marker: &Path) {
        fs::create_dir_all(dir).expect("fake bin");
        let shown = marker.display();
        fs::write(
            dir.join("gh"),
            format!(
                "#!/bin/sh\n[ \"$1 $2\" = \"release view\" ] && exit 1\necho ran > '{shown}'\n"
            ),
        )
        .expect("fake gh");
        fs::write(
            dir.join("gh.cmd"),
            format!("@if \"%1 %2\"==\"release view\" exit /b 1\r\n@echo ran> \"{shown}\"\r\n"),
        )
        .expect("fake gh");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(dir.join("gh"), fs::Permissions::from_mode(0o755)).expect("chmod");
        }
    }

    #[test]
    fn a_github_launcher_stages_an_external_input_without_publishing() {
<<<<<<< HEAD
        let root_dir = dx_test_scratch::scratch("github").unwrap();
=======
        let root_dir = scratch("github").unwrap();
>>>>>>> origin/main
        let root = root_dir.path();
        let marker = root.join("gh-ran");
        let bin = root.join("bin");
        fake_gh(&bin, &marker);
        let out = root.join("out");
        let path = env::join_paths(
            iter::once(bin).chain(env::split_paths(&env::var_os("PATH").unwrap_or_default())),
        )
        .expect("PATH");
        let config = config_for("DX_GITHUB_PROGRAM");
        let run = dx_testing::run(
            &program("DX_GITHUB_PROGRAM"),
            &[out.to_string_lossy().as_ref()],
            &[
                ("DX_DEPLOY_CONFIG", config.to_string_lossy().as_ref()),
                ("PATH", path.to_string_lossy().as_ref()),
            ],
        )
        .expect("launcher runs");
        assert!(run.status.success(), "{}", run.combined());
        let staging = out.join("identity_github-release");
        for real in [input("DX_TARBALL"), input("DX_NOTICE")] {
            let copy = staging.join(file_name(&real.path));
            assert_eq!(
                bytes(&copy),
                bytes(&real.path),
                "{} differs",
                copy.display()
            );
        }
        assert!(!marker.exists(), "a dry run must not publish with gh");
    }

    #[test]
    fn a_github_launcher_names_a_missing_external_key() {
        let tarball = input("DX_TARBALL");
        let notice = input("DX_NOTICE");
<<<<<<< HEAD
        let root_dir = dx_test_scratch::scratch("github-missing").unwrap();
=======
        let root_dir = scratch("github-missing").unwrap();
>>>>>>> origin/main
        let root = root_dir.path();
        let manifest = write_manifest(root, &[(tarball.key.as_str(), tarball.path.as_path())]);
        let out = root.join("out");
        let run = launch(
            "DX_GITHUB_PROGRAM",
            &out,
            &[("RUNFILES_MANIFEST_FILE", &manifest)],
        );
        assert_eq!(run.status.code(), Some(1_i32));
        let text = stderr(&run);
        assert!(text.contains(&notice.key), "{text}");
        assert!(!out.join("identity_github-release").exists());
    }

    #[test]
    fn an_apparent_repository_name_resolves_to_the_canonical_input() {
        let notice = input("DX_NOTICE");
        let (canonical, rest) = notice.key.split_once('/').expect("repository key");
        assert_ne!(canonical, "consumer_archive_repo", "{}", notice.key);
        let apparent = format!("consumer_archive_repo/{rest}");
        let mapped = rlocation(&apparent).expect("the parent maps the apparent name");
        assert_eq!(bytes(&mapped), bytes(&notice.path));
        let child = Resolver::for_binary(&program("DX_GITHUB_PROGRAM"))
            .expect("the launcher carries its own runfiles");
        let own = child
            .lookup(&apparent)
            .expect("the child maps the apparent name");
        assert_eq!(bytes(&own), bytes(&notice.path));
<<<<<<< HEAD
        drop(child.lookup("other_repo/NOTICE.txt").unwrap_err());
=======
        let unknown = child
            .lookup("other_repo/NOTICE.txt")
            .expect_err("an unknown repository does not resolve");
        assert!(!format!("{unknown:?}").is_empty());
>>>>>>> origin/main
    }
}
