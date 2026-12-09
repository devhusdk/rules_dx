#![expect(
    clippy::disallowed_methods,
    reason = "tests run local programs under the Bazel test timeout"
)]
//! Exit-code behaviour of the pantry binary.

#[cfg(test)]
mod tests {
    use dx_testing::exit_codes::{stderr, text};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};
    use std::sync::{Mutex, PoisonError};

    static SPAWN: Mutex<()> = Mutex::new(());

    fn isolated(binary: &Path, scratch: &Path) -> PathBuf {
        let dir = scratch.join("isolated");
        fs::create_dir_all(&dir).expect("isolated dir");
        let copy = dir.join(binary.file_name().expect("binary name"));
        let _bytes = fs::copy(binary, &copy).expect("binary copies");
        copy
    }

    fn pantry(args: &[&str], working_dir: Option<&PathBuf>, runfiles: bool) -> Output {
        let _spawn = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
        let scratch = dx_test_scratch::scratch("pantry").expect("scratch");
        let binary = dx_testing::env_file("PANTRY_BIN");
        let mut command = Command::new(if runfiles {
            binary
        } else {
            isolated(&binary, scratch.path())
        });
        let mut configured = command
            .args(args)
            .current_dir(scratch.path())
            .env_remove("BUILD_WORKING_DIRECTORY");
        if !runfiles {
            configured = ["RUNFILES_DIR", "RUNFILES_MANIFEST_FILE", "TEST_SRCDIR"]
                .iter()
                .fold(configured, |cmd, var| cmd.env_remove(var));
        }
        if let Some(dir) = working_dir {
            configured = configured.env("BUILD_WORKING_DIRECTORY", dir);
        }
        configured.output().expect("pantry runs")
    }

    #[test]
    fn malformed_menu_exits_4() {
        let bad = dx_testing::env_file("PANTRY_BAD_MENU");
        let run = pantry(&[bad.to_str().expect("utf-8 path")], None, true);
        assert_eq!(run.status.code(), Some(4i32));
        assert!(
            stderr(&run).contains("line 2: bad price"),
            "{}",
            stderr(&run)
        );
    }

    #[test]
    fn missing_menu_exits_4() {
        let run = pantry(&["absent.csv"], None, true);
        assert_eq!(run.status.code(), Some(4i32));
        assert_eq!(stderr(&run), "pantry: cannot open absent.csv\n");
    }

    #[test]
    fn unavailable_runfiles_exit_3() {
        let run = pantry(&[], None, false);
        assert_eq!(run.status.code(), Some(3i32), "{}", stderr(&run));
    }

    #[test]
    fn packaged_menu_is_found_from_any_directory() {
        let run = pantry(&[], None, true);
        assert_eq!(run.status.code(), Some(0i32), "{}", stderr(&run));
        assert!(text(&run.stdout).contains("total dessert 790\n"));
    }

    #[test]
    fn relative_menu_resolves_against_the_invoking_directory() {
        let menu = dx_testing::env_file("PANTRY_MENU");
        let dir = menu.parent().expect("parent").to_path_buf();
        let run = pantry(&["menu.csv"], Some(&dir), true);
        assert_eq!(run.status.code(), Some(0i32), "{}", stderr(&run));
        assert!(text(&run.stdout).contains("total main 3830\n"));
    }
}
