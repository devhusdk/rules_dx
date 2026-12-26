use dx_testing::{env_file, path_text, run, write};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalafmt_alone_reads_the_shipped_config_and_exits_apart_for_parse_and_config_errors() {
        let scalafmt = env_file("SCALAFMT");
        let shipped = path_text(&env_file("SHIPPED_CONFIG"));
        let bad = path_text(&env_file("BAD_CONFIG"));
        let scratch = dx_test_scratch::tempdir("dx-scalafmt-errors-");
        let work = scratch.path();
        let broken = work.join("Broken.scala");
        let fine = work.join("Fine.scala");
        write(
            &broken,
            "package fixtures.scalafmt\n\nobject Sample {\n  def greet = (\n}\n",
        );
        write(
            &fine,
            "package fixtures.scalafmt\n\nobject Sample {\n  def greet = 1\n}\n",
        );

        let clean = run(
            &scalafmt,
            &["--config", &shipped, "--list", &path_text(&fine)],
            &[],
        )
        .expect("run scalafmt");
        assert!(
            clean.status.code() == Some(0i32),
            "the shipped config exited {:?}, expected 0\n{}",
            clean.status.code(),
            clean.stderr
        );

        let parse = run(
            &scalafmt,
            &["--config", &shipped, "--list", &path_text(&broken)],
            &[],
        )
        .expect("run scalafmt");
        assert!(
            parse.status.code() == Some(2i32) && parse.stderr.contains("Broken.scala:5: error"),
            "parse error exited {:?}, expected 2 naming Broken.scala\n{}",
            parse.status.code(),
            parse.stderr
        );

        let config = run(
            &scalafmt,
            &["--config", &bad, "--list", &path_text(&fine)],
            &[],
        )
        .expect("run scalafmt");
        assert!(
            config.status.code() == Some(8i32) && config.stderr.contains("noSuchOption"),
            "config error exited {:?}, expected 8 naming noSuchOption\n{}",
            config.status.code(),
            config.stderr
        );
    }
}
