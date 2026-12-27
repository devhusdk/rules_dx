use super::{registry, resolve};
use crate::dependency_sets::validation::{
    POWERSHELL_PACKAGE_CHARSET, RUBY_PACKAGE_CHARSET, hub_set, validate_package,
};
use crate::dependency_sets::{
    DependencySetsError, Ecosystem, Registry, ResolvedSet, Selection, check_backend_settings,
};
use dx_testing::cli::strings;

fn pinned() -> Registry {
    registry(&[
        (
            "gems",
            Ecosystem::Ruby,
            &["apps/rb/Gemfile"],
            &["apps/rb/ruby.lock.json", "apps/rb/Gemfile.lock"],
        ),
        (
            "modules",
            Ecosystem::PowerShell,
            &["tools/ps/PSGallery.requirements.psd1"],
            &["tools/ps/powershell.lock.json"],
        ),
    ])
}

#[test]
fn cpan_module_names_allow_double_colons() {
    for good in ["Moo", "Text::CSV", "Text::CSV_XS"] {
        validate_package(Ecosystem::Cpan, good).expect(good);
    }
    for bad in ["Text::", "::CSV", "Text:CSV", "Text::CSV-XS", ""] {
        assert!(validate_package(Ecosystem::Cpan, bad).is_err(), "{bad}");
    }
}

#[test]
fn composer_names_are_a_vendor_and_a_name() {
    for good in ["monolog/monolog", "symfony/polyfill-mbstring", "a_b/c.d"] {
        validate_package(Ecosystem::Composer, good).expect(good);
    }
    for bad in ["monolog", "a/", "/b", "a/b/c", "-a/b", "a/..", ""] {
        assert!(validate_package(Ecosystem::Composer, bad).is_err(), "{bad}");
    }
}

#[test]
fn ruby_and_powershell_sets_load_as_ecosystems() {
    let registry = pinned();
    assert_eq!(registry.names(), vec!["gems", "modules"]);
    let gems = registry.find("gems").expect("gems");
    assert_eq!(gems.ecosystem, Ecosystem::Ruby);
    assert_eq!(ResolvedSet::of(gems).dir, "apps/rb");
    let modules = registry.find("modules").expect("modules");
    assert_eq!(modules.ecosystem, Ecosystem::PowerShell);
    assert_eq!(Ecosystem::parse("ruby"), Some(Ecosystem::Ruby));
    assert_eq!(Ecosystem::Ruby.manifest_name(), "Gemfile");
    assert_eq!(Ecosystem::Ruby.supported_check(), "check");
    assert_eq!(Ecosystem::Ruby.supported_update(), "update");
    assert_eq!(
        Ecosystem::Ruby.supported_operations(),
        "check, update, audit"
    );
    assert_eq!(Ecosystem::parse("powershell"), Some(Ecosystem::PowerShell));
    assert_eq!(
        Ecosystem::PowerShell.manifest_name(),
        "PSGallery.requirements.psd1"
    );
    assert_eq!(Ecosystem::PowerShell.supported_check(), "check");
    assert_eq!(Ecosystem::PowerShell.supported_update(), "update");
    assert_eq!(Ecosystem::Uv.supported_operations(), "check, update, audit");
    assert_eq!(
        Ecosystem::Npm.supported_operations(),
        "check, update, audit"
    );
    assert_eq!(Ecosystem::parse("rubygems"), None);
    assert_eq!(Ecosystem::parse("PowerShell"), None);
}

#[test]
fn pinned_sets_must_declare_the_lock_beside_their_manifest() {
    let registry = pinned();
    let scratch = dx_test_scratch::tempdir("dx-dependency-sets-pinned-");
    let workspace = scratch.path().to_path_buf();
    for name in ["gems", "modules"] {
        let set = ResolvedSet::of(registry.find(name).expect("set"));
        assert_eq!(check_backend_settings(&workspace, &set), Ok(()), "{name}");
    }
    for (ecosystem, manifest, lock, want) in [
        (
            "ruby",
            "apps/rb/Gemfile",
            "apps/rb/gems.locked",
            "apps/rb/ruby.lock.json",
        ),
        ("ruby", "Gemfile", "other/ruby.lock.json", "ruby.lock.json"),
        (
            "powershell",
            "tools/ps/PSGallery.requirements.psd1",
            "tools/ps/lock.json",
            "tools/ps/powershell.lock.json",
        ),
    ] {
        let kind = Ecosystem::parse(ecosystem).expect("known");
        let set = ResolvedSet::of(
            &hub_set("a", kind, strings(&[manifest]), strings(&[lock])).expect("valid"),
        );
        let error = check_backend_settings(&workspace, &set).expect_err("missing lock");
        assert_eq!(
            error,
            DependencySetsError::MissingPinnedLock {
                ecosystem: Ecosystem::parse(ecosystem).expect("known").name(),
                name: "a".to_owned(),
                path: want.to_owned(),
            },
            "{ecosystem} {lock}"
        );
        assert!(error.to_string().contains(want), "{error}");
    }
}

#[test]
fn pinned_packages_use_the_plain_charset() {
    let registry = pinned();
    for (set, package) in [
        ("gems", "rspec-core"),
        ("gems", "nokogiri"),
        ("gems", "Ruby_Gem.2"),
        ("modules", "Pester"),
        ("modules", "Az.Accounts"),
    ] {
        let resolved = resolve(&registry, &[format!("{set}:{package}")])
            .unwrap_or_else(|error| panic!("{set}:{package}: {error}"));
        assert_eq!(
            resolved[0].request,
            Selection::Packages(vec![package.to_owned()])
        );
    }
    for (set, package, reason) in [
        ("gems", "a b", RUBY_PACKAGE_CHARSET),
        ("gems", "rails@7", RUBY_PACKAGE_CHARSET),
        ("gems", "a;rm", RUBY_PACKAGE_CHARSET),
        ("modules", "Az/Accounts", POWERSHELL_PACKAGE_CHARSET),
        ("modules", "Az Accounts", POWERSHELL_PACKAGE_CHARSET),
    ] {
        assert_eq!(
            resolve(&registry, &[format!("{set}:{package}")]),
            Err(DependencySetsError::InvalidPackage {
                package: package.to_owned(),
                reason,
                set: set.to_owned(),
            }),
            "{set}:{package}"
        );
    }
}
