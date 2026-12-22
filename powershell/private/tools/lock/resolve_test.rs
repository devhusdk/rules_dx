#[cfg(test)]
mod tests {

    use dx_lock::{Error, Outcome, Spec};
    use dx_lock_testing::FixtureFetch;
    use powershell_lock::{Powershell, parse_requirements};
    use std::path::Path;

    const MANIFEST: &str = "@{
    # Versions are exact.
    Pester = '5.7.1'
    PSScriptAnalyzer = '1.25.0'
}
";

    fn archives() -> FixtureFetch {
        FixtureFetch::new(&[
            ("/Pester/5.7.1", "PESTER"),
            ("/PSScriptAnalyzer/1.25.0", "PSSA"),
        ])
    }

    fn lock(dir: &Path, archives: &FixtureFetch) -> Result<Outcome, Error> {
        let hub = dx_families::hub("powershell").expect("powershell is registered");
        dx_lock_testing::lock(&Spec::from(hub), dir, &Powershell::default(), archives)
    }

    #[test]
    fn pinned_modules_write_the_golden_lock() {
        let hub = dx_families::hub("powershell").expect("powershell is registered");
        let dir = dx_lock_testing::dir_with(&[(&hub.manifest, MANIFEST)]);
        let archives = archives();
        assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Written));
        assert_eq!(archives.asked().len(), 2);
        dx_lock_testing::assert_golden(
            "GOLDEN",
            &dir.path().join(hub.lock.as_deref().expect("lock")),
            "powershell/private/tools/lock/testdata/golden.lock.json",
        );
    }

    #[test]
    fn a_fresh_lock_downloads_nothing() {
        let hub = dx_families::hub("powershell").expect("powershell is registered");
        let dir = dx_lock_testing::dir_with(&[(&hub.manifest, MANIFEST)]);
        assert_eq!(lock(dir.path(), &archives()), Ok(Outcome::Written));
        let archives = archives();
        assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Fresh));
        assert_eq!(archives.asked().len(), 0usize);
    }

    #[test]
    fn requirements_that_cannot_be_locked_say_why() {
        for (text, want) in [
            (
                "@{\n    Pester = 5.7.1\n}\n",
                "\"Pester = 5.7.1\" is not a Name = 'version' entry",
            ),
            (
                "@{\n    Pester = '5.7.1\n}\n",
                "\"Pester = '5.7.1\" is not a Name = 'version' entry",
            ),
            (
                "@{\n    Pester = ''\n}\n",
                "\"Pester = ''\" is not a Name = 'version' entry",
            ),
            (
                "@{\n    '../Pester' = '5.7.1'\n}\n",
                "\"'../Pester' = '5.7.1'\" is not a Name = 'version' entry",
            ),
            (
                "@{\n    Pester\n}\n",
                "\"Pester\" is not a Name = 'version' entry",
            ),
            ("@{\n    # Pester = '5.7.1'\n}\n", "no module is listed"),
            (
                "@{\n    Pester = '1'\n    'Pester' = '2'\n}\n",
                "Pester is listed twice",
            ),
        ] {
            let error = parse_requirements(text).expect_err(want);
            assert_eq!(error.to_string(), want);
        }
    }
}
