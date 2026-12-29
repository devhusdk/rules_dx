use super::*;

#[test]
fn bep_stderr_reads_progress_from_the_build_event_file() {
    let scratch = dx_test_scratch::tempdir("dx-state-loss-");
    let bep = scratch.path().join("bep.bin");
    let stream = dx_bep_testing::encode_stream(concat!(
        "{\"id\":{\"progress\":{}},\"progress\":{\"stderr\":\"WARNING: Build option --cpu has changed, discarding analysis cache.\\n\"}}\n",
        "{\"id\":{\"started\":{}},\"started\":{}}",
    ))
    .expect("encode");
    std::fs::write(&bep, stream).expect("write bep");
    let flag = format!("{BEP_FILE}{}", bep.display());
    let cases: [(Vec<String>, Option<&str>); 2] = [
        (
            vec!["bazel".to_owned(), "build".to_owned(), flag],
            Some("WARNING: Build option --cpu has changed, discarding analysis cache.\n"),
        ),
        (vec!["bazel".to_owned(), "build".to_owned()], None),
    ];
    for (argv, expected) in cases {
        assert_eq!(bep_stderr(&argv).as_deref(), expected, "{argv:?}");
    }
}

#[test]
fn a_loss_in_the_build_events_names_its_cause() {
    let options = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    let cases: [(Option<ServerLoss>, Option<AnalysisLoss>, &[&str]); 5] = [
        (None, None, &[]),
        (
            Some(ServerLoss::NewOptions(options(&["host_jvm_args"]))),
            Some(AnalysisLoss::OptionsChanged(options(&[
                "copt",
                "@@r+//a:flag",
            ]))),
            &[
                "the startup options differ: --host_jvm_args",
                "Build options --copt, --@@r+//a:flag have changed",
            ],
        ),
        (
            Some(ServerLoss::Unresponsive),
            Some(AnalysisLoss::PreviousBuild),
            &[
                "the running server did not respond",
                "--discard_analysis_cache was used in the previous build",
            ],
        ),
        (
            Some(ServerLoss::NewVersion),
            None,
            &["the running server was another Bazel version"],
        ),
        (
            None,
            Some(AnalysisLoss::Other),
            &["the build configuration has changed"],
        ),
    ];
    for (server, analysis, want) in cases {
        let evidence = FailureEvidence {
            analysis,
            server,
            ..FailureEvidence::default()
        };
        let events = reported(&evidence);
        let found: Vec<&str> = events.iter().map(|event| event.detail.as_str()).collect();
        assert_eq!(found, want, "{evidence:?}");
    }
}
