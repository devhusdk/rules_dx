use dx_lock::{Error, Outcome, Package, Spec};
use dx_lock_testing::FixtureFetch;
use perl_lock::Cpan;

const CPANFILE: &str = "requires 'Text::CSV', '== 2.06';\nrequires \"Clone::PP\", '== 1.09';\n";

const SNAPSHOT: &str = "# carton snapshot format: version 1.0
DISTRIBUTIONS
  Clone-PP-1.09
    pathname: N/NE/NEILB/Clone-PP-1.09.tar.gz
    provides:
      Clone::PP 1.09
    requirements:
      ExtUtils::MakeMaker 0
  Text-CSV-2.06
    pathname: I/IS/ISHIGAKI/Text-CSV-2.06.tar.gz
    provides:
      Text::CSV 2.06
      Text::CSV_PP 2.06
    requirements:
      Clone::PP 0
      Text::CSV_PP 0
      perl 5.006
";

fn packages(manifest: &str, snapshot: &str) -> Result<Vec<Package>, Error> {
    perl_lock::packages(
        &dx_cpanfile::parse(manifest).expect("cpanfile").modules,
        snapshot,
    )
}

fn archives() -> FixtureFetch {
    FixtureFetch::new(&[
        ("/Text-CSV-2.06.tar.gz", "TEXT_CSV"),
        ("/Clone-PP-1.09.tar.gz", "CLONE_PP"),
    ])
}

fn set() -> dx_lock_testing::TempDir {
    let hub = dx_families::hub("cpan").expect("cpan is registered");
    dx_lock_testing::dir_with(&[
        (&hub.manifest, CPANFILE),
        (hub.state.as_deref().expect("state"), SNAPSHOT),
    ])
}

fn lock(dir: &std::path::Path, archives: &FixtureFetch) -> Result<Outcome, Error> {
    let hub = dx_families::hub("cpan").expect("cpan is registered");
    dx_lock_testing::lock(&Spec::from(hub), dir, &Cpan::default(), archives)
}

#[test]
fn the_snapshot_writes_the_golden_lock() {
    let hub = dx_families::hub("cpan").expect("cpan is registered");
    let dir = set();
    let archives = archives();
    assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Written));
    assert_eq!(archives.asked().len(), 2);
    dx_lock_testing::assert_golden(
        "GOLDEN",
        &dir.path().join(hub.lock.as_deref().expect("lock")),
        "perl/private/tools/lock/testdata/golden.lock.json",
    );
}

#[test]
fn a_fresh_lock_downloads_nothing() {
    let dir = set();
    assert_eq!(lock(dir.path(), &archives()), Ok(Outcome::Written));
    let archives = archives();
    assert_eq!(lock(dir.path(), &archives), Ok(Outcome::Fresh));
    assert_eq!(archives.asked(), Vec::<String>::new());
}

#[test]
fn a_module_that_ships_with_perl_needs_no_distribution() {
    let manifest = format!("{CPANFILE}requires 'Test::More';\nrequires 'JSON::PP';\n");
    assert_eq!(packages(&manifest, SNAPSHOT), packages(CPANFILE, SNAPSHOT));
}

#[test]
fn requirements_become_distribution_deps() {
    let packages = packages(CPANFILE, SNAPSHOT).expect("packages");
    let csv = packages
        .iter()
        .find(|item| item.name == "Text-CSV")
        .expect("Text-CSV");
    assert_eq!(csv.version, "2.06");
    assert_eq!(csv.deps, vec!["Clone-PP".to_owned()]);
    assert_eq!(csv.archives[0].strip_prefix, "Text-CSV-2.06");
}

#[test]
fn every_release_name_carton_writes_is_locked() {
    for (release, name, version) in [
        ("Moo-Role-2.0-TRIAL", "Moo-Role", "2.0-TRIAL"),
        ("Unicode-Transliterate.0.3", "Unicode-Transliterate", "0.3"),
        ("Business-BR-CNJ-Format", "Business-BR-CNJ-Format", "undef"),
    ] {
        let snapshot = format!(
            "# carton snapshot format: version 1.0\nDISTRIBUTIONS\n  {release}\n    pathname: A/{release}.tar.gz\n"
        );
        let found = packages("", &snapshot).expect(release);
        assert_eq!(found[0].name, name);
        assert_eq!(found[0].version, version);
        assert_eq!(found[0].archives[0].strip_prefix, release);
    }
}

#[test]
fn a_snapshot_without_distributions_is_locked() {
    let hub = dx_families::hub("cpan").expect("cpan is registered");
    let dir = dx_lock_testing::dir_with(&[
        (&hub.manifest, "requires 'perl', '5.036';\n"),
        (
            hub.state.as_deref().expect("state"),
            "# carton snapshot format: version 1.0\nDISTRIBUTIONS\n",
        ),
    ]);
    assert_eq!(lock(dir.path(), &archives()), Ok(Outcome::Written));
}

#[test]
fn a_module_outside_the_snapshot_is_refused() {
    for manifest in [
        "requires 'perl', '5.036';\nrequires 'Moo';\n",
        "requires('Moo', '2.0');\n",
        "on 'test' => sub { requires 'Moo'; };\n",
    ] {
        let error = packages(manifest, SNAPSHOT).expect_err(manifest);
        assert_eq!(
            error.to_string(),
            "Moo is in no distribution of the snapshot; run carton install"
        );
    }
}

#[test]
fn a_requirement_is_checked_against_the_version_in_the_snapshot() {
    let snapshot = |version: &str| {
        format!(
            "# carton snapshot format: version 1.0\nDISTRIBUTIONS\n  A-1\n    pathname: A/A-1.tar.gz\n    provides:\n      A {version}\n"
        )
    };
    for (found, range, accepted) in [
        ("2.06", "2.06", true),
        ("2.06", "2.0600", true),
        ("2.06", "2.07", false),
        ("2.06", "2.5", false),
        ("2.06", "== 2.06", true),
        ("2.06", "== 2.05", false),
        ("2.06", "!= 2.06", false),
        ("2.06", ">= 2.0, < 3", true),
        ("2.06", ">= 1, != 2.06", false),
        ("2.06", "<= 2.05", false),
        ("2.06", "> 2.05", true),
        ("2.06", "> 2.06", false),
        ("2.06", "v2.60.0", true),
        ("2.06", "v2.61.0", false),
        ("v1.2.10", ">= 1.2.9", true),
        ("1.2.3", "== v1.2.3", true),
        ("1.002003", "== 1.2.3", true),
        ("2.000_001", ">= 2.000001", true),
        ("undef", "0", true),
        ("undef", "1", false),
    ] {
        for manifest in [
            format!("requires 'A', '{range}';\n"),
            format!("on 'test' => sub {{ requires 'A' => '{range}'; }};\n"),
        ] {
            let result = packages(&manifest, &snapshot(found));
            assert_eq!(result.is_ok(), accepted, "{found} {range}: {result:?}");
        }
    }
}

#[test]
fn a_version_that_the_lock_step_cannot_accept_says_why() {
    for (found, range, want) in [
        (
            "1.0",
            ">= 2",
            "A 1.0 of the snapshot does not satisfy `>= 2` of the cpanfile; run `dx update --apply cpan:A`",
        ),
        (
            "1.0",
            "~> 1",
            "A: cannot read the version requirement `~> 1` of the cpanfile",
        ),
        (
            "one",
            "1",
            "A: cannot read the version `one` of the snapshot",
        ),
    ] {
        let snapshot = format!(
            "# carton snapshot format: version 1.0\nDISTRIBUTIONS\n  A-1\n    pathname: A/A-1.tar.gz\n    provides:\n      A {found}\n"
        );
        let error = packages(&format!("requires 'A', '{range}';\n"), &snapshot).expect_err(want);
        assert_eq!(error.to_string(), want);
    }
}

#[test]
fn a_missing_snapshot_names_the_command_that_writes_it() {
    let hub = dx_families::hub("cpan").expect("cpan is registered");
    let dir = dx_lock_testing::dir_with(&[(&hub.manifest, CPANFILE)]);
    let error = lock(dir.path(), &archives()).expect_err("no snapshot");
    assert_eq!(
        error.to_string(),
        "cpanfile.snapshot does not exist; run `dx update --apply cpan` to write it"
    );
}

#[test]
fn a_broken_cpanfile_is_named() {
    let hub = dx_families::hub("cpan").expect("cpan is registered");
    let dir = set();
    dx_testing::write(
        &dir.path().join(&hub.manifest),
        "requires 'Clone::PP';\nrequires 'Text::CSV;\n",
    );
    let error = lock(dir.path(), &archives()).expect_err("unclosed string");
    assert!(
        error.to_string().starts_with("cpanfile: line 2: "),
        "{error}"
    );
}

#[test]
fn a_snapshot_that_cannot_be_locked_says_why() {
    const PINNED: &str = "DISTRIBUTIONS\n  A-1\n    pathname: A/A-1.tar.gz\n";
    for (snapshot, want) in [
        (
            PINNED.to_owned(),
            "is not a carton snapshot of format version 1.0",
        ),
        (
            format!(
                "# carton snapshot format: version 1.0\n{PINNED}  A-2\n    pathname: A/A-2.tar.gz\n"
            ),
            "A is pinned twice",
        ),
    ] {
        let error = packages("", &snapshot).expect_err(want);
        assert_eq!(error.to_string(), want);
    }
}
