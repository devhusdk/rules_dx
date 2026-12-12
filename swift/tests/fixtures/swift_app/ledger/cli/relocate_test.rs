//! Checks that a copied ledger binary runs from another directory without a build path.

#[cfg(test)]
mod tests {
    use dx_testing::{CommandExt as _, contains_bytes, copy_executable, env_rlocation, read_bytes};
    use std::process::Command;

    #[test]
    fn relocated_binary_runs_and_embeds_no_build_path() {
        let scratch = dx_test_scratch::scratch("reloc dir").expect("scratch");
        let work = scratch.path();
        let ledger = work.join("ledger");
        copy_executable(&env_rlocation("LEDGER"), &ledger);

        let run = Command::new(&ledger)
            .args(["tea=250", "milk=120"])
            .env_clear()
            .run_output()
            .expect("run relocated ledger");
        let out = format!(
            "{}{}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
        assert!(run.status.success(), "exit {}: {out}", run.status);
        let mode = out.find("mode: strict").expect("mode line");
        assert!(
            out[mode..].contains("total: 370"),
            "unexpected output: {out}"
        );

        let dynamic = Command::new(env_rlocation("READELF"))
            .arg("--dynamic")
            .arg(&ledger)
            .run_output()
            .expect("run readelf");
        assert!(dynamic.status.success(), "readelf failed");
        let dynamic = String::from_utf8_lossy(&dynamic.stdout);
        assert!(
            !dynamic.contains("RUNPATH") && !dynamic.contains("RPATH"),
            "binary has a RUNPATH: {dynamic}"
        );

        let bytes = read_bytes(&ledger);
        for needle in ["external/", "execroot"] {
            assert!(
                !contains_bytes(&bytes, needle.as_bytes()),
                "binary embeds a build path: {needle}"
            );
        }
    }
}
