//! Checks that the hello binary has no RUNPATH and needs no Swift runtime or external library.

#[cfg(test)]
mod tests {
    use dx_testing::{CommandExt as _, env_rlocation};
    use std::process::Command;

    #[test]
    fn links_statically_without_runpath() {
        let run = Command::new(env_rlocation("READELF"))
            .arg("--dynamic")
            .arg(env_rlocation("HELLO"))
            .run_output()
            .expect("run readelf");
        assert!(run.status.success(), "readelf failed: {}", run.status);
        let dynamic = String::from_utf8_lossy(&run.stdout);
        assert!(
            !dynamic.contains("RUNPATH") && !dynamic.contains("RPATH"),
            "binary has a RUNPATH: {dynamic}"
        );
        let needed: Vec<&str> = dynamic
            .lines()
            .filter(|line| {
                line.contains("NEEDED")
                    && (line.contains("libswiftCore") || line.contains("external/"))
            })
            .collect();
        assert!(
            needed.is_empty(),
            "binary needs a Swift runtime or external library: {needed:?}"
        );
    }
}
