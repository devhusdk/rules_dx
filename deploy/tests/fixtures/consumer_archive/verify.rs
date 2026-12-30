#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::{env_file, env_text};
    use std::process::Command;
    use std::{env, fs};

    fn field<'text>(identity: &'text str, key: &str) -> &'text str {
        identity
            .lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix(": "))
            .unwrap_or_else(|| panic!("IDENTITY.txt must carry '{key}'\n{identity}"))
    }

    #[test]
    fn archive_checksum_matches() {
        let tarball = env_file("DX_ARCHIVE_TARBALL");
        let checksum = env_file("DX_ARCHIVE_CHECKSUM");
        let text = fs::read_to_string(&checksum).expect("read checksum");
        let expected = text.split_whitespace().next().expect("checksum field");
        let actual = dx_testing::sha256_file(&tarball).expect("hash tarball");
        assert_eq!(
            expected,
            actual,
            "checksum mismatch for {}",
            tarball.display()
        );
    }

    #[test]
    fn archive_marks_only_the_app_executable() {
        let app = dx_path::host::host_filename(&env_text("DX_ARCHIVE_APP"));
        let runtime = env::var("DX_ARCHIVE_RUNTIME").unwrap_or_default();
        let mut expected: Vec<(String, u32)> = ["IDENTITY.txt", "NOTICE", "resources/banner.txt"]
            .into_iter()
            .chain(runtime.split_terminator(','))
            .map(|member| (member.to_owned(), 0o644))
            .collect();
        expected.push((app, 0o755));
        expected.sort();
        let modes = dx_deploy_tools::archive_modes(&env_file("DX_ARCHIVE_TARBALL"))
            .expect("read archive modes");
        assert_eq!(modes, expected);
    }

    #[test]
    fn archive_relocates_and_runs() {
        let app_name = dx_path::host::host_filename(&env_text("DX_ARCHIVE_APP"));
        let scratch = dx_test_scratch::tempdir(&app_name);
        let dir = scratch.path().join("installed");
        let _members = dx_deploy_tools::archive_extract(&env_file("DX_ARCHIVE_TARBALL"), &dir)
            .expect("extract the archive");
        let identity = fs::read_to_string(dir.join("IDENTITY.txt")).expect("read IDENTITY.txt");
        assert_eq!(field(&identity, "arch"), env::consts::ARCH);
        assert_eq!(field(&identity, "os"), env::consts::OS);
        assert_eq!(field(&identity, "linkage"), "dynamic");
        let rundir = scratch.path().join("run");
        fs::create_dir_all(&rundir).expect("run dir");
        let output = Command::new(dir.join(&app_name))
            .current_dir(&rundir)
            .run_output()
            .expect("relocated app must execute");
        assert!(
            output.status.success(),
            "relocated app failed\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains(&env_text("DX_ARCHIVE_BANNER")),
            "relocated app must load its resource\n{stdout}"
        );
        assert!(
            stdout.contains(&env_text("DX_ARCHIVE_GREETING")),
            "relocated app must call its native dependency\n{stdout}"
        );
        let notice = fs::read_to_string(dir.join("NOTICE")).expect("read NOTICE");
        assert!(
            notice.contains(&env_text("DX_ARCHIVE_NOTICE")),
            "archive must carry the license-words file\n{notice}"
        );
    }
}
