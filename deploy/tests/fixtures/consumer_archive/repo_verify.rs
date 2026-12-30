#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::read;
    use std::process::Command;
    use std::{env, fs};

    const BANNER: &str = "dx-external-archive-marker\nbanner-external-v1\n";
    const NOTICE: &str =
        "external-release NOTICE\nThird-party licenses for the external consumer application.\n";
    const GREET_MESSAGE: &str = "Hello from the external native library, external";

    fn verify(variable: &str, name: &str, runtime: &str) {
        let tarball = dx_testing::env_file(variable);
        let scratch = dx_test_scratch::tempdir(name);
        let dir = scratch.path().join("installed");
        let extracted =
            dx_deploy_tools::archive_extract(&tarball, &dir).expect("extract the archive");
        let members: Vec<&str> = extracted.iter().map(|entry| entry.0.as_str()).collect();
        let app = dx_path::host::host_filename("external_app");
        let mut expected: Vec<&str> = ["IDENTITY.txt", "NOTICE", &app, "resources/banner.txt"]
            .into_iter()
            .chain(runtime.split_terminator(','))
            .collect();
        expected.sort_unstable();
        assert_eq!(
            members,
            expected,
            "unexpected members in {}",
            tarball.display()
        );
        assert_eq!(read(&dir.join("NOTICE")), NOTICE, "NOTICE bytes in {name}");
        assert_eq!(
            read(&dir.join("resources").join("banner.txt")),
            BANNER,
            "banner bytes in {name}"
        );
        let identity = read(&dir.join("IDENTITY.txt"));
        assert!(
            identity.starts_with(&format!("name: {name}\n")),
            "IDENTITY.txt must name {name}\n{identity}"
        );
        let rundir = scratch.path().join("run");
        fs::create_dir_all(&rundir).expect("run dir");
        let output = Command::new(dir.join(&app))
            .current_dir(&rundir)
            .run_output()
            .expect("extracted app must execute");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "extracted app from {name} failed\n{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            stdout.contains("external_app resource: dx-external-archive-marker"),
            "app from {name} must load its resource\n{stdout}"
        );
        assert!(
            stdout.contains(GREET_MESSAGE),
            "app from {name} must call its native dependency\n{stdout}"
        );
    }

    #[test]
    fn workspace_package_archive_has_relative_layout() {
        let runtime = env::var("DX_ARCHIVE_RUNTIME").unwrap_or_default();
        verify("DX_WORKSPACE_TARBALL", "external_release", &runtime);
    }

    #[test]
    fn external_root_package_archive_has_relative_layout() {
        verify("DX_REPO_ROOT_TARBALL", "repo_root_release", "");
    }

    #[test]
    fn external_nested_package_archive_has_relative_layout() {
        verify("DX_REPO_NESTED_TARBALL", "repo_nested_release", "");
    }
}
