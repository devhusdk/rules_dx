use std::path::Path;

#[must_use]
#[track_caller]
pub fn host_facts() -> Vec<(String, String)> {
    dx_testing::env_text("DX_HOST_FACTS")
        .split(' ')
        .map(|fact| {
            let (name, value) = fact.split_once('=').expect("a name and a value");
            (name.to_owned(), value.to_owned())
        })
        .collect()
}

#[must_use]
#[track_caller]
pub fn stored_values(image: &Path, expressions: &[String]) -> Vec<String> {
    let scratch = dx_test_scratch::tempdir("julia_system_image");
    let values = scratch.path().join("values");
    let mut args = vec![
        "--startup-file=no".to_owned(),
        format!("--sysimage={}", image.display()),
        format!("--output-ji={}", scratch.path().join("unused.ji").display()),
        dx_testing::env_rlocation("DX_SCRIPT").display().to_string(),
        values.display().to_string(),
    ];
    args.extend_from_slice(expressions);
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let run =
        dx_testing::run(&dx_testing::env_rlocation("DX_JULIA"), &args, &[]).expect("spawn julia");
    assert!(run.status.success(), "julia failed: {}", run.stderr);
    std::fs::read_to_string(values)
        .expect("read the values")
        .lines()
        .map(str::to_owned)
        .collect()
}
