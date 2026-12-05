//! Asserts the independent consumer's own adapter, features and release build.

#[cfg(test)]
mod tests {
    use std::fs;

    #[test]
    fn consumer_adapter_keeps_its_features_and_flags() {
        let output = fs::read_to_string(dx_testing::env_file("DX_SHARED_CONSUMER_PROBE"))
            .expect("read probe");
        assert_eq!(
            output,
            "id,done,title\n\
             1,false,Review the shared core\n\
             2,true,Wire the consumer app\n\
             3,false,Consumer native task\n\
             summary tasks=3 done=1 open=2 assets=1\n\
             runtime=default\n",
        );
    }

    #[test]
    fn consumer_release_runs_relocated() {
        let scratch = dx_test_scratch::scratch("consumer-release").unwrap();
        let dir = scratch.path();
        let source = dx_testing::env_file("DX_SHARED_CONSUMER_RELEASE");
        let bin = dir.join(source.file_name().expect("binary file name"));
        let _copied = fs::copy(&source, &bin).expect("relocate");
        let board_file = dir.join("board.txt");
        fs::write(&board_file, "[ ] Relocate the release\n").expect("write board");
        let board = board_file.to_str().expect("utf8 path");
        let result = dx_testing::run(&bin, &[board, "done 1"], &[("CONSUMER_RUNTIME", "release")])
            .expect("run the consumer release");
        assert!(result.status.success(), "stderr: {}", result.stderr);
        assert_eq!(
            result.stdout,
            "id,done,title\n1,true,Relocate the release\nsummary tasks=1 done=1 open=0 assets=0\nruntime=release\n",
        );
        let missing =
            dx_testing::run(&bin, &[board, "done 5"], &[]).expect("run the consumer release");
        assert_eq!(missing.status.code(), Some(1i32));
        assert_eq!(missing.stderr, "err:no_such_task\n");
    }
}
