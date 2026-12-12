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
