//! Checks the gpu probe reports an unavailable or undeclared device.

#[cfg(test)]
mod tests {
    use std::fs;

    use dx_testing::env_file;
    use dx_testing::serde_json::{Value, from_str, json};
    use dx_testing_image::fatbin;

    #[test]
    fn a_host_without_a_visible_gpu_fails_as_unavailable() {
        let outputs_guard = dx_test_scratch::scratch("gpu-outputs").unwrap();
        let outputs = outputs_guard.path();
        let outputs_dir = outputs.to_str().unwrap();
        let run = dx_testing::run(
            &env_file("DX_GPU_TEST"),
            &[],
            &[
                ("CUDA_VISIBLE_DEVICES", ""),
                ("TEST_UNDECLARED_OUTPUTS_DIR", outputs_dir),
            ],
        )
        .unwrap();
        assert_eq!(run.status.code(), Some(1_i32), "{}", run.combined());
        let first = run.stderr.lines().next().unwrap_or_default();
        assert!(first.starts_with("unavailable: "), "{}", run.combined());
        let facts = dx_testing::read_json(&outputs.join("gpu_facts.json")).unwrap();
        assert_eq!(facts["schema"], "dx.cuda.gpu_facts.v1", "{facts}");
        assert_eq!(facts["status"], "unavailable", "{facts}");
        assert_eq!(
            facts["reason"],
            first.trim_start_matches("unavailable: "),
            "{facts}"
        );
        for key in [
            "min_compute_capability",
            "min_driver",
            "runtime",
            "device_compute_capability",
            "device_driver",
        ] {
            assert!(
                facts["declared"][key]
                    .as_str()
                    .is_some_and(|value| !value.is_empty()),
                "declared {key} is not carried into the facts: {facts}"
            );
        }
        assert!(facts["runtime"].is_string(), "{facts}");
        assert!(facts["device"].is_null(), "{facts}");
        assert_eq!(
            facts["checks"],
            json!([]),
            "{facts}"
        );
        let line = run
            .stdout
            .lines()
            .find_map(|line| line.strip_prefix("dx-gpu-facts: "))
            .unwrap_or_else(|| panic!("no dx-gpu-facts line: {}", run.combined()));
        let logged: Value = from_str(line).unwrap();
        assert_eq!(logged, facts);
    }

    #[test]
    fn missing_declarations_fail_before_any_cuda_call() {
        let outputs_guard = dx_test_scratch::scratch("gpu-declared").unwrap();
        let outputs = outputs_guard.path();
        let run = dx_testing::run(
            &env_file("DX_GPU_TEST"),
            &[],
            &[
                ("DX_GPU_MIN_CC", ""),
                ("TEST_UNDECLARED_OUTPUTS_DIR", outputs.to_str().unwrap()),
            ],
        )
        .unwrap();
        assert_eq!(run.status.code(), Some(1_i32), "{}", run.combined());
        assert_eq!(
            run.stderr.lines().next(),
            Some("fail: DX_GPU_MIN_CC is missing or not X.Y"),
            "{}",
            run.combined()
        );
        let facts = dx_testing::read_json(&outputs.join("gpu_facts.json")).unwrap();
        assert_eq!(facts["status"], "fail");
        assert!(facts["driver"].is_null(), "{facts}");
    }

    #[test]
    fn an_undeclared_device_fails_before_any_cuda_call() {
        let undeclared = env_file("DX_GPU_TEST_UNDECLARED");
        let outputs_guard = dx_test_scratch::scratch("gpu-undeclared").unwrap();
        let outputs = outputs_guard.path();
        let run = dx_testing::run(
            &undeclared,
            &[],
            &[("TEST_UNDECLARED_OUTPUTS_DIR", outputs.to_str().unwrap())],
        )
        .unwrap();
        assert_eq!(run.status.code(), Some(1_i32), "{}", run.combined());
        assert_eq!(
            run.stderr.lines().next(),
            Some("fail: the declared GPU compute capability is missing or not X.Y"),
            "{}",
            run.combined()
        );
        let facts = dx_testing::read_json(&outputs.join("gpu_facts.json")).unwrap();
        assert_eq!(facts["status"], "fail");
        assert!(facts["driver"].is_null(), "{facts}");
    }

    #[test]
    fn the_probe_links_the_static_runtime() {
        let bytes = fs::read(env_file("DX_GPU_TEST")).unwrap();
        let needed = fatbin::needed_libraries(&bytes).unwrap();
        assert!(!needed.is_empty(), "the binary links libc dynamically");
        assert!(
            needed.iter().all(|lib| {
                let lowered = lib.to_ascii_lowercase();
                !lowered.starts_with("libcudart")
                    && !lowered.starts_with("cudart")
                    && !lowered.starts_with("libcuda.")
                    && lowered != "nvcuda.dll"
            }),
            "the probe must link the static runtime and load the driver at run time: {needed:?}"
        );
    }
}
