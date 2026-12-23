#[cfg(all(test, unix))]
mod tests {
    use dx_testing::{CommandExt as _, assert_exit_code, env_file, executable_script, read, write};
    use std::path::{self, Path, PathBuf};
    use std::process::{Command, Output};

    const FAKE_TOOL: &str = r#"#!/bin/sh
{
  pwd
  printf '%s\n' "$@"
  for arg; do case $arg in @*) /bin/cat "${arg#@}" ;; esac; done
} > "$DX_LOG"
for object in bazel-out/bin/_dx_link/dx/*.o; do
  if [ -e "$object" ]; then /bin/cat "$object" >> "$DX_LOG"; fi
done
exit "$DX_EXIT"
"#;

    const TEMP: &str = "bazel-out/bin/rustcAb12Cd";

    struct Execroot {
        _scratch: dx_test_scratch::TempDir,
        root: PathBuf,
    }

    impl Execroot {
        fn new() -> Self {
            let scratch = dx_test_scratch::tempdir("msvc_tools");
            let root = scratch
                .path()
                .canonicalize()
                .expect("scratch")
                .join("_main");
            executable_script(&root.join("external/llvm/rust-lld"), FAKE_TOOL);
            write(&root.join(TEMP).join("symbols.o"), "object\n");
            Self {
                _scratch: scratch,
                root,
            }
        }

        fn log(&self) -> String {
            read(&self.root.join("log"))
        }

        fn response_file(&self, lines: &[&str]) -> String {
            let file = self.root.join(TEMP).join("linker-arguments");
            let text = lines.join("\"\n\"").replace("ROOT", &self.shown());
            write(&file, format!("\"{text}\"\n"));
            format!("@{}", file.display())
        }

        fn run(&self, tool: &str, dir: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
            let binary = path::absolute(env_file(tool)).expect("tool path");
            Command::new(binary)
                .args(args)
                .current_dir(dir)
                .env_remove("TARGET_AR")
                .env("DX_EXIT", "0")
                .env("DX_LOG", self.root.join("log"))
                .env("PATH", self.root.join("external/llvm"))
                .envs(envs.iter().copied())
                .run_output()
                .expect("run the tool")
        }

        fn shown(&self) -> String {
            self.root.display().to_string()
        }
    }

    #[test]
    fn the_linker_sees_relative_paths_and_copies_of_the_rustc_temp_files() {
        for (exit, code) in [("0", 0), ("3", 3)] {
            let execroot = Execroot::new();
            let arguments = execroot.response_file(&[
                "/OUT:ROOT/bazel-out/bin/dx.exe",
                "ROOT/bazel-out/bin/rustcAb12Cd/symbols.o",
                "/LIBPATH:ROOT/external/sdk",
                "kernel32.lib",
            ]);
            let output = execroot.run(
                "MSVC_LINK",
                &execroot.root,
                &["-flavor", "link", &arguments],
                &[("DX_EXIT", exit)],
            );
            assert_exit_code(&output, code);
            let log = execroot.log();
            let start = format!(
                "{}\n-flavor\nlink\n@bazel-out/bin/_dx_link/dx/linker-arguments\n",
                execroot.shown()
            );
            assert!(log.starts_with(&start), "{log}");
            let end = "\"/OUT:bazel-out/bin/dx.exe\"\n\"bazel-out/bin/_dx_link/dx/symbols.o\"\n\"/LIBPATH:external/sdk\"\n\"kernel32.lib\"\nobject\n";
            assert!(log.ends_with(end), "{log}");
            assert!(
                !execroot.root.join("bazel-out/bin/_dx_link/dx").exists(),
                "the copies are deleted after exit {exit}"
            );
        }
    }

    #[test]
    fn the_librarian_runs_at_the_execroot_from_a_build_script_directory() {
        let execroot = Execroot::new();
        let crate_dir = execroot.root.join("external/ring");
        write(
            &crate_dir.join("lib.rsp"),
            format!("\"{}/bazel-out/bin/a.o\"\n", execroot.shown()),
        );
        let ar = execroot.root.join("external/llvm/rust-lld");
        let output = execroot.run(
            "MSVC_LIB",
            &crate_dir,
            &["/nologo", "@lib.rsp"],
            &[("DX_EXIT", "4"), ("TARGET_AR", &*ar.to_string_lossy())],
        );
        assert_exit_code(&output, 4);
        assert_eq!(
            execroot.log(),
            format!(
                "{}\n/nologo\n@external/ring/lib.rsp\n\"bazel-out/bin/a.o\"\n",
                execroot.shown()
            )
        );
    }

    #[test]
    fn a_run_that_cannot_start_its_tool_says_why() {
        let execroot = Execroot::new();
        for (tool, dir, args, envs, wanted) in [
            (
                "MSVC_LINK",
                execroot.root.as_path(),
                &["kernel32.lib"][..],
                &[][..],
                "msvc_link: no /OUT: argument\n",
            ),
            (
                "MSVC_LINK",
                &execroot.root,
                &["/OUT:dx.exe"],
                &[("PATH", "/nonexistent")],
                "msvc_link: rust-lld is not on PATH\n",
            ),
            (
                "MSVC_LINK",
                Path::new("/"),
                &["/OUT:dx.exe"],
                &[],
                "msvc_link: no bazel-out in ",
            ),
            (
                "MSVC_LIB",
                &execroot.root,
                &["a.o"],
                &[],
                "msvc_lib: TARGET_AR is not set\n",
            ),
        ] {
            let output = execroot.run(tool, dir, args, envs);
            assert_exit_code(&output, 1);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.starts_with(wanted), "{wanted:?}: {stderr}");
        }
        assert!(!execroot.root.join("log").exists());
    }
}
