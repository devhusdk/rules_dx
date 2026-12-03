//! Reads the real JVM tier files and checks what each tier turns on.
use dx_testing::resolve_runfiles;

fn tier(path: &str) -> String {
    std::fs::read_to_string(resolve_runfiles(&format!(
        "_main/core/quality/tiers/{path}"
    )))
    .unwrap_or_else(|error| panic!("{path}: {error}"))
}

#[test]
fn pmd_strict_covers_every_category_with_only_incorrect_excludes() {
    let strict = tier("pmd/strict.xml");
    for category in [
        "bestpractices",
        "codestyle",
        "design",
        "documentation",
        "errorprone",
        "multithreading",
        "performance",
        "security",
    ] {
        assert!(
            strict.contains(&format!("category/java/{category}.xml/")),
            "strict PMD lacks the {category} category"
        );
    }
    // The only rules left out are the ones that contradict another check or the formatter.
    for omitted in [
        "AtLeastOneConstructor",
        "LocalVariableDeclarationShouldBeAtStartOfBlock",
        "LoosePackageCoupling",
        "WrongTestAnnotation",
    ] {
        assert!(
            !strict.contains(&format!("/{omitted}\"")),
            "strict PMD still lists {omitted}"
        );
    }
    let rules = strict.matches("<rule ref").count();
    assert!(rules >= 290, "strict PMD lists only {rules} rules");
}

#[test]
fn pmd_standard_is_smaller_than_strict_and_skips_style_categories() {
    let (standard, strict) = (tier("pmd/standard.xml"), tier("pmd/strict.xml"));
    assert!(!standard.contains("category/java/codestyle.xml"));
    assert!(!standard.contains("category/java/documentation.xml"));
    assert!(standard.matches("<rule ref").count() < strict.matches("<rule ref").count());
}

#[test]
fn detekt_strict_turns_everything_on_but_the_license_header() {
    let strict = tier("detekt/strict.yml");
    assert!(strict.contains("warningsAsErrors: true"));
    let inactive = strict.matches("active: false").count();
    assert_eq!(inactive, 1, "strict detekt has {inactive} inactive rules");
    assert!(strict.contains("AbsentOrWrongFileLicense:\n    active: false"));
    assert!(tier("detekt/standard.yml").contains("warningsAsErrors: false"));
}

#[test]
fn scalafix_strict_adds_syntax_bans_standard_leaves_out() {
    let (standard, strict) = (tier("scalafix/standard.conf"), tier("scalafix/strict.conf"));
    for option in [
        "noDefaultArgs",
        "noSemicolons",
        "noUniversalEquality",
        "noVars",
        "noNulls",
    ] {
        assert!(strict.contains(option), "strict scalafix lacks {option}");
        assert!(!standard.contains(option), "standard scalafix has {option}");
    }
    assert!(standard.contains("noReturns"));
}
