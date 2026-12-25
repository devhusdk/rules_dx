#[cfg(test)]
mod tests {
    use dx_testing::{CommandExt as _, assert_exit_code, env_file};
    use std::process::Command;

    #[test]
    fn a_union_of_two_types_with_one_simple_name_is_named_in_the_error() {
        let dir = dx_test_scratch::tempdir("cc_union_names");
        let output = Command::new(env_file("AVROGENCPP"))
            .arg("-i")
            .arg(env_file("SCHEMA"))
            .arg("-o")
            .arg(dir.path().join("same_names.hh"))
            .run_output()
            .expect("run avrogencpp");
        assert_exit_code(&output, 1);
        let stderr = String::from_utf8_lossy(&output.stderr);
        for name in ["dx.both.Pair.points", "dx.a.Point", "dx.b.Point"] {
            assert!(stderr.contains(name), "{name} is missing: {stderr}");
        }
    }
}
