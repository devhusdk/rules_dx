use super::*;
use crate::resolve::exclude::apply;
use dx_process::Scope;
use dx_testing::cli::strings;

fn noted<'rule>(
    name: &'rule str,
    tags: &[&'rule str],
    attributes: (Option<&'rule str>, Option<&'rule str>),
) -> Noted<'rule> {
    Noted {
        name,
        owner: attributes.0,
        tags: tags.iter().copied().collect(),
        target: attributes.1,
    }
}

fn package() -> Checks {
    let mut checks = Checks::default();
    for (name, tags) in [
        ("//p:x", &["dx-has-checks"][..]),
        ("//p:x_min_os", &[]),
        ("//p:hand", &["dx-has-checks", "manual"]),
        ("//p:quiet", &["dx-has-checks", "no-lint"]),
        ("//p:fz_bin", &["dx-has-checks", "dx-public-fz", "manual"]),
        ("//p:plain", &["dx-public-other", "no-lint"]),
        ("@ext//p:x", &["dx-has-checks"]),
    ] {
        assert_eq!(checks.note(&noted(name, tags, (None, None))), Ok(false));
    }
    for (name, tags, owner, target) in [
        ("//p:x.lint", &["dx-lint"][..], "x", "//p:x_min_os"),
        ("//p:x.format", &["dx-format"], "x", "//p:x"),
        (
            "//p:hand.lint",
            &["dx-lint", "dx-manual-owner"],
            "hand",
            "//p:hand",
        ),
        ("//p:fz_bin.lint", &["dx-lint"], "fz_bin", "//p:fz_bin"),
    ] {
        let tags: Vec<&str> = ["dx-check", "manual"].iter().chain(tags).copied().collect();
        assert_eq!(
            checks.note(&noted(name, &tags, (Some(owner), Some(target)))),
            Ok(true)
        );
    }
    assert_eq!(
        checks.note(&noted(
            "//p:x.docs",
            &["dx-check", "dx-output", "manual"],
            (None, Some("//p:x"))
        )),
        Ok(true)
    );
    checks.reach("//q:alias", "//p:x");
    checks
}

fn select(
    checks: &Checks,
    targets: &[&str],
    excludes: &[&str],
    command: Command,
) -> Result<SelectedChecks, ResolveError> {
    let (targets, excludes) = (strings(targets), strings(excludes));
    let named = ResolvedScope {
        scope: Scope::Labels(targets.clone()),
        targets: targets.clone(),
        excluded: Vec::new(),
        kept: Vec::new(),
    };
    let resolved = apply(named, &excludes, &targets)?;
    checks.select(&resolved, &excludes, command)
}

#[test]
fn a_scope_selects_the_checks_of_the_owners_it_reaches() {
    let checks = package();
    for (targets, excludes, selected, manual, opted_out) in [
        (
            &["//p/..."][..],
            &[][..],
            &["//p:fz_bin.lint", "//p:x.lint"][..],
            &["//p:hand"][..],
            &["//p:quiet"][..],
        ),
        (&["//p:x"], &[], &["//p:x.lint"], &[], &[]),
        (&["//p:x_min_os"], &[], &["//p:x.lint"], &[], &[]),
        (&["//p:x.lint"], &[], &["//p:x.lint"], &[], &[]),
        (&["//q:alias"], &[], &["//p:x.lint"], &[], &[]),
        (&["//q:all"], &[], &["//p:x.lint"], &[], &[]),
        (&["//q:all"], &["//p/..."], &[], &[], &[]),
        (&["//q:alias"], &["//p/..."], &["//p:x.lint"], &[], &[]),
        (&["//p:x"], &["//p/..."], &["//p:x.lint"], &[], &[]),
        (&["//p:fz"], &[], &["//p:fz_bin.lint"], &[], &[]),
        (&["//p:hand"], &[], &["//p:hand.lint"], &[], &[]),
        (&["//p:quiet"], &[], &[], &[], &["//p:quiet"]),
        (&["//p:plain"], &[], &[], &[], &[]),
        (
            &["//..."],
            &["//p:x", "//p:hand", "//p:quiet"],
            &["//p:fz_bin.lint"],
            &[],
            &[],
        ),
    ] {
        let got = select(&checks, targets, excludes, Command::Lint)
            .expect("every owner has a check or opts out");
        assert_eq!(got.labels(), strings(selected), "{targets:?} {excludes:?}");
        let set = |labels: &[&str]| strings(labels).into_iter().collect::<BTreeSet<_>>();
        assert_eq!(got.manual, set(manual), "{targets:?}");
        assert_eq!(got.opted_out, set(opted_out), "{targets:?}");
    }
}

#[test]
fn a_check_is_reported_under_its_owner() {
    let got = select(&package(), &["//p:x_min_os"], &[], Command::Lint).expect("select");
    assert_eq!(
        got.owners,
        BTreeMap::from([("//p:x.lint".to_owned(), "//p:x".to_owned())])
    );
}

#[test]
fn an_owner_without_a_check_fails() {
    for targets in [&["//p:quiet"][..], &["//p/..."]] {
        let error = select(
            &package(),
            targets,
            &["//p:hand", "//p:fz_bin"],
            Command::Format,
        )
        .expect_err("no format check");
        assert_eq!(
            error.to_string(),
            "//p:quiet is tagged dx-has-checks but has no format check; remove the tag"
        );
    }
}

#[test]
fn a_check_target_that_does_not_say_what_it_checks_is_an_error() {
    for (tags, owner, target, missing) in [
        (&["dx-check"][..], Some("x"), Some("//p:x"), "command"),
        (&["dx-check", "dx-lint"], None, Some("//p:x"), "owner"),
        (&["dx-check", "dx-lint"], Some("x"), None, "target"),
    ] {
        let error = Checks::default()
            .note(&noted("//p:x.lint", tags, (owner, target)))
            .expect_err("incomplete check target");
        assert!(
            error.contains("//p:x.lint") && error.contains(missing),
            "{error}"
        );
    }
}
