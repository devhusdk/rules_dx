#[cfg(test)]
mod tests {
    use dx_testing::exit_codes::{stderr, stdout};
    use dx_testing::{
        CommandExt as _, assert_exit_code, contains_bytes, copy_executable, env_file, read_bytes,
        runfiles_manifest, scratch_dir, write,
    };
    use std::collections::BTreeSet;
    use std::ffi::OsString;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};

    const RUNFILES_VARS: [&str; 5] = [
        "JAVA_RUNFILES",
        "RUNFILES_DIR",
        "RUNFILES_MANIFEST_FILE",
        "RUNFILES_MANIFEST_ONLY",
        "TEST_SRCDIR",
    ];

    struct Case {
        args: &'static [&'static str],
        dir: &'static str,
        jvm_flags: &'static str,
        stdout: &'static str,
    }

    const CASES: [Case; 4] = [
        Case {
            args: &["plain", "two words", r#"say "hi""#, r"C:\two words\", "é"],
            dir: "arguments",
            jvm_flags: "",
            stdout: "attribute=set\nenvironment=null\ncommand=null\nmanifest only=1\nplain\ntwo words\nsay \"hi\"\nC:\\two words\\\né\n",
        },
        Case {
            args: &["--jvm_flag=-Dlauncher.command=two words", "plain"],
            dir: "flags",
            jvm_flags: "-Xms8m -Dlauncher.environment=set",
            stdout: "attribute=set\nenvironment=set\ncommand=two words\nmanifest only=1\nplain\n",
        },
        Case {
            args: &["--classpath_limit=0", "plain"],
            dir: "long class path",
            jvm_flags: "",
            stdout: "attribute=set\nenvironment=null\ncommand=null\nmanifest only=1\nplain\n",
        },
        Case {
            args: &["plain"],
            dir: "two words é",
            jvm_flags: "",
            stdout: "attribute=set\nenvironment=null\ncommand=null\nmanifest only=1\nplain\n",
        },
    ];

    fn staged_entry(entry: &str, dir: &Path) -> String {
        let Some((key, jar)) = entry.split_once(' ').filter(|(key, _)| {
            key.contains("/java/tests/launcher/")
                && Path::new(key)
                    .extension()
                    .is_some_and(|suffix| suffix == "jar")
        }) else {
            return format!("{entry}\n");
        };
        let copy = dir.join("app.jar");
        let _bytes = fs::copy(jar, &copy).unwrap_or_else(|error| panic!("copy {jar}: {error}"));
        format!("{key} {}\n", copy.display())
    }

    fn stage(name: &str) -> PathBuf {
        let dir = scratch_dir(name);
        let exe = dir.join("app.exe");
        copy_executable(&env_file("LAUNCHER_APP"), &exe);
        let manifest: String = runfiles_manifest()
            .lines()
            .map(|entry| staged_entry(entry, &dir))
            .collect();
        assert!(
            dir.join("app.jar").is_file(),
            "the app jar is not in the manifest"
        );
        write(&dir.join("app.exe.runfiles_manifest"), manifest);
        exe
    }

    fn launch(exe: &Path, args: &[&str], jvm_flags: &str) -> Output {
        let mut command = Command::new(exe);
        for name in RUNFILES_VARS {
            let _command = command.env_remove(name);
        }
        command
            .args(args)
            .env("JVM_FLAGS", jvm_flags)
            .run_output()
            .expect("the launcher starts")
    }

    fn names(dir: &Path) -> BTreeSet<OsString> {
        fs::read_dir(dir)
            .expect("the staged directory reads")
            .map(|entry| entry.expect("a staged entry reads").file_name())
            .collect()
    }

    #[test]
    fn the_app_gets_its_arguments_flags_and_class_path() {
        for case in &CASES {
            let exe = stage(case.dir);
            let dir = exe.parent().expect("the launcher has a directory");
            let staged = names(dir);
            let run = launch(&exe, case.args, case.jvm_flags);
            assert_eq!(stdout(&run), case.stdout, "{}: {}", case.dir, stderr(&run));
            assert_exit_code(&run, 7);
            assert_eq!(names(dir), staged, "{} left files", case.dir);
        }
    }

    #[test]
    fn printed_paths_are_whole() {
        let exe = stage("print");
        let java = launch(&exe, &["--print_javabin"], "");
        assert_exit_code(&java, 0);
        let java = stdout(&java);
        assert!(Path::new(java.trim_end()).is_file(), "{java}");
        let command = launch(
            &exe,
            &["--classpath_limit=0", "--print_launcher_command"],
            "",
        );
        assert_exit_code(&command, 0);
        let command = stdout(&command);
        assert_eq!(command.lines().next(), java.lines().next());
        assert!(
            command.lines().any(|arg| arg.ends_with("-classpath.txt")),
            "{command}"
        );
    }

    #[test]
    fn the_launcher_declares_long_path_support() {
        let launcher = read_bytes(&env_file("LAUNCHER_APP"));
        assert!(contains_bytes(&launcher, b"longPathAware"));
    }
}
