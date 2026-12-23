#[cfg(test)]
mod tests {
    use dx_testing::{CommandExt as _, env_file, env_text};
    use std::process::Command;

    fn run(toy: &str) -> (bool, String) {
        let dir = dx_test_scratch::tempdir("rebuilt-identical");
        let output = Command::new(env_file(&format!("DX_{toy}_TEST")))
            .env(
                "DX_REBUILT_IDENTICAL_MANIFEST",
                env_text(&format!("DX_{toy}_MANIFEST")),
            )
            .env_remove("TEST_UNDECLARED_OUTPUTS_DIR")
            .current_dir(dir.path())
            .run_output()
            .expect("run the test");
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        (output.status.success(), stderr)
    }

    fn fails_with(toy: &str, reasons: &[&str]) {
        let (passed, stderr) = run(toy);
        assert!(!passed, "{toy} passed");
        for reason in reasons {
            assert!(stderr.contains(reason), "{toy}: no {reason:?} in {stderr}");
        }
        assert_eq!(stderr.lines().count(), 1, "{toy}: {stderr}");
    }

    const REPLAY: &str = "in the build and the replay of";

    const REBUILD: &str = "in the first build and the second build of";

    #[test]
    fn an_action_that_writes_the_time_zone_fails_with_the_default_environment() {
        fails_with(
            "TIME_ZONE_DEFAULT_ENV",
            &["differs from byte 5: ", REBUILD, "RebuiltIdenticalToy"],
        );
    }

    #[test]
    fn an_action_that_writes_the_time_zone_fails_when_both_builds_share_it() {
        fails_with("TIME_ZONE", &["differs from byte 5: ", REPLAY]);
    }

    #[test]
    fn an_action_that_writes_its_output_path_fails() {
        fails_with(
            "OUTPUT_PATH",
            &[
                "output_path_output_path.txt (",
                "differs from byte ",
                REBUILD,
            ],
        );
    }

    #[test]
    fn a_mapped_action_that_writes_a_random_number_fails() {
        fails_with("RANDOM", &["random_random.txt (", REPLAY]);
    }

    #[test]
    fn a_difference_in_only_an_intermediate_output_fails() {
        fails_with("INTERMEDIATE", &["intermediate_random.txt (", REPLAY]);
    }

    #[test]
    fn a_tree_with_a_different_file_fails() {
        fails_with("TREE", &["tree_random/sub/file (", REPLAY]);
    }

    #[test]
    fn a_target_without_an_action_fails() {
        fails_with("NO_ACTION", &["no spawn action"]);
    }

    #[test]
    fn a_shared_action_that_cannot_be_replayed_fails() {
        fails_with(
            "UNREPLAYABLE",
            &["RebuiltIdenticalToy, and it cannot be replayed: runfiles tree"],
        );
    }

    #[test]
    fn an_output_of_an_unvisited_target_fails() {
        fails_with("UNVISITED", &["no visited target writes "]);
    }

    #[test]
    fn an_input_that_an_aspect_writes_unseen_fails() {
        fails_with(
            "ASPECT_INPUT",
            &["no visited target writes ", "_fixed.note"],
        );
    }

    #[test]
    fn a_fixed_text_passes() {
        for toy in ["FIXED", "FIXED_TREE"] {
            assert_eq!(run(toy), (true, String::new()), "{toy}");
        }
    }
}
