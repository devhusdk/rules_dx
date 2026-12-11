#[cfg(test)]
mod tests {

    use dx_lock::{Error, Outcome};
    use dx_lock_testing::FixtureFetch;
    use powershell_lock::{Powershell, parse_requirements};
    use std::path::Path;

    const MANIFEST: &str = "@{
    # Versions are exact.
    Pester = '5.7.1'
    PSScriptAnalyzer = '1.25.0'
}
";

    fn assert_refused(text: &str) {
        let refusal = parse_requirements(text).unwrap_err();
        assert_ne!(format!("{refusal:?}"), "");
    }

    fn archives() -> FixtureFetch {
        FixtureFetch::new(&[
            ("/Pester/5.7.1", "PESTER"),
            ("/PSScriptAnalyzer/1.25.0", "PSSA"),
        ])
    }

    fn lock(dir: &Path, archives: &FixtureFetch) -> Result<Outcome, Error> {
        let hub = dx_families::hub("powershell").expect("powershell is registered");
        dx_lock_testing::lock(
            &Powershell::spec(hub),
            dir,
            &Powershell::default(),
            archives,
        )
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
    fn a_line_that_is_not_an_entry_is_refused() {
        assert_refused("@{\n    Pester = 5.7.1\n}\n");
        assert_refused("@{\n}\n");
        assert_refused("@{\n Pester = '1'\n Pester = '2'\n}\n");
    }
}
