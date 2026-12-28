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

    const FAILURES: &[(&str, &[&str])] = &[
        ("ASPECT_INPUT", &[UNSEEN, "_no_action.note of "]),
        ("COMPILES_MISSING", &["the test compares no Missing action"]),
        ("COMPILE_DATA", &["_random_random.txt (", REPLAY]),
        ("EXTERNAL_INPUT", &[UNSEEN, "defs.note of "]),
        ("EXTERNAL_INTERMEDIATE", &["defs.note (", REPLAY]),
        #[cfg(not(windows))]
        (
            "HIDDEN_TOOL",
            &["RebuiltIdenticalToy, and it cannot be replayed: tools has no "],
        ),
        ("INTERMEDIATE", &["_intermediate_random.txt (", REPLAY]),
        ("LINK", &["no spawn action"]),
        ("NO_ACTION", &["no spawn action"]),
        #[cfg(not(windows))]
        ("OUTPUT_PATH", &["_output_path_output_path.txt (", REBUILD]),
        ("PENDING_OTHER_FILE", &["_random_random.txt (", REPLAY]),
        ("PENDING_OTHER_MNEMONIC", &["_random_random.txt (", REPLAY]),
        #[cfg(not(windows))]
        ("PENDING_REPLAY_ERROR", &["it cannot be replayed"]),
        (
            "PENDING_STABLE",
            &[
                "no difference RebuiltIdenticalToy:.txt: remove it from the pending line that names #1",
            ],
        ),
        (
            "PENDING_VANISHED",
            &["no difference RebuiltIdenticalToy:_gone.txt: remove it"],
        ),
        ("RANDOM", &["_random_random.txt (", REPLAY]),
        ("REPLAYED_RANDOM", &["_no_action.note (", REPLAY]),
        ("RUNFILE", &["_random_random.txt (", REPLAY]),
        ("SYMLINK", &["_symlink.link (", REBUILD]),
        ("TEMPLATE", &[UNSEEN, "_template of "]),
        ("TIME_ZONE", &["differs from byte 5: ", REPLAY]),
        (
            "TIME_ZONE_DEFAULT_ENV",
            &["differs from byte 5: ", UNMAPPED, "RebuiltIdenticalToy"],
        ),
        ("TOOL_OUTPUT", &["both builds use one output of "]),
        ("TOOL_RUNFILE", &["both builds use one output of "]),
        ("TREE", &["_tree_random/sub/file (", REPLAY]),
        ("TWO_CONFIGURATIONS", &["_random_in_opt.txt (", REPLAY]),
        ("UNMAPPED", &["_unmapped_random.txt (", UNMAPPED]),
        ("UNMAPPED_INPUT", &["_unmapped_random.txt (", UNMAPPED]),
        #[cfg(not(windows))]
        (
            "UNSTABLE_MAPPED",
            &["both builds share the unstable RebuiltIdenticalToy of "],
        ),
        (
            "UNSTABLE_MISSING",
            &["no action has the unstable mnemonic Missing"],
        ),
        (
            "UNSTABLE_OUTPUT",
            &[
                "the unstable RebuiltIdenticalToy of ",
                " writes a default output or a runfile: ",
            ],
        ),
    ];

    const REBUILD: &str = "in the first build and the second build of";

    const REPLAY: &str = "in the build and the replay of";

    const UNMAPPED: &str = if cfg!(windows) { REPLAY } else { REBUILD };

    const UNSEEN: &str = "no action the test sees writes ";

    #[test]
    fn each_unstable_or_unchecked_target_fails_for_only_that_reason() {
        for (toy, reasons) in FAILURES {
            let (passed, stderr) = run(toy);
            assert!(!passed, "{toy} passed");
            assert!(!stderr.is_empty(), "{toy} failed without a message");
            for line in stderr.lines() {
                for reason in *reasons {
                    assert!(line.contains(reason), "{toy}: no {reason:?} in {line}");
                }
            }
        }
    }

    const STABLE_WITHOUT_PATH_MAPPING: &[&str] = if cfg!(windows) {
        &["HIDDEN_TOOL", "OUTPUT_PATH", "UNSTABLE_MAPPED"]
    } else {
        &[]
    };

    #[test]
    fn a_stable_target_passes() {
        for toy in [
            "COMPILES",
            "EXTERNAL_GIVEN",
            "FIXED",
            "FIXED_TREE",
            "LINK_WITH_REASON",
            "LISTED_TOOL",
            "LINK_INPUT",
            "MODE",
            "REPLAYED_FIXED",
            "STABLE_RUNFILE",
            "TWO_STABLE_CONFIGURATIONS",
            "UNSTABLE_INTERMEDIATE",
        ]
        .iter()
        .chain(STABLE_WITHOUT_PATH_MAPPING)
        {
            assert_eq!(run(toy), (true, String::new()), "{toy}");
        }
    }
    #[test]
    fn a_pending_target_passes_and_shows_its_differences() {
        for (toy, shown) in [
            ("PENDING", REPLAY),
            ("PENDING_INTERMITTENT", " this time: a reason"),
            ("PENDING_UNSEEN", UNSEEN),
        ] {
            let (passed, stderr) = run(toy);
            assert!(passed, "{toy}: {stderr}");
            assert!(stderr.contains(shown), "{toy}: {stderr}");
        }
    }
}
