use super::{licenses_schema, security_schema};
use crate::exception::{load_security, validate_exception, validate_uncovered};
use crate::license_policy::{load_licenses, validate_license_inventory};

const SECURITY_TOML: &str = include_str!("../../../security.toml");
const LICENSES_TOML: &str = include_str!("../../../license.toml");

const AUDIT_DOC: &str = include_str!("../../../docs/cli/commands/audit.md");
const CONFIG_DOC: &str = include_str!("../../../docs/cli/commands/config.md");

fn validator(schema: &str) -> jsonschema::Validator {
    jsonschema::validator_for(&serde_json::from_str(schema).unwrap()).unwrap()
}

fn toml_value(text: &str) -> serde_json::Value {
    toml::from_str(text).unwrap()
}

#[test]
fn repo_files_match_their_schemas() {
    let security = validator(&security_schema());
    assert!(security.is_valid(&toml_value(SECURITY_TOML)));
    let licenses = validator(&licenses_schema());
    assert!(licenses.is_valid(&toml_value(LICENSES_TOML)));
}

#[test]
fn typo_key_is_rejected() {
    let security = validator(&security_schema());
    assert!(!security.is_valid(&toml_value("fail_when = []")));
    let licenses = validator(&licenses_schema());
    assert!(!licenses.is_valid(&toml_value("[plicy]\nblocked = []")));
}

#[test]
fn an_empty_file_is_valid_and_extends_is_unknown() {
    for schema in [security_schema(), licenses_schema()] {
        let schema_2 = validator(&schema);
        assert!(schema_2.is_valid(&toml_value("")));
        assert!(!schema_2.is_valid(&toml_value("extends = \"base.toml\"")));
    }
}

fn toml_examples(heading: &str) -> Vec<&'static str> {
    let section = AUDIT_DOC
        .split("\n## ")
        .find_map(|part| part.strip_prefix(heading)?.strip_prefix('\n'))
        .unwrap_or_else(|| panic!("audit.md has no section {heading:?}"));
    let examples: Vec<&str> = section
        .split("```toml\n")
        .skip(1)
        .filter_map(|rest| rest.split("```").next())
        .collect();
    assert!(!examples.is_empty(), "{heading} has no toml example");
    examples
}

#[test]
fn the_audit_page_examples_load() {
    for example in toml_examples("`security.toml`") {
        let policy = load_security(Some(example)).unwrap_or_else(|error| panic!("{error}"));
        for entry in &policy.uncovered {
            validate_uncovered(entry, "2026-12-25").unwrap_or_else(|error| panic!("{error}"));
        }
        for entry in &policy.exceptions {
            validate_exception(entry, "2026-12-25").unwrap_or_else(|error| panic!("{error}"));
        }
    }
    for example in toml_examples("`license.toml`") {
        let policy = load_licenses(Some(example)).unwrap_or_else(|error| panic!("{error}"));
        for entry in &policy.inventory {
            validate_license_inventory(entry).unwrap_or_else(|error| panic!("{error}"));
        }
    }
}

fn table_keys(file: &str, table: &str) -> Vec<String> {
    let heading = format!("### {file} {table}");
    let section = CONFIG_DOC
        .split("\n### ")
        .map(|part| format!("### {part}"))
        .find(|part| {
            part.strip_prefix(&heading)
                .is_some_and(|rest| rest.starts_with('\n'))
        })
        .unwrap_or_else(|| panic!("config.md has no section {heading:?}"));
    section
        .lines()
        .filter_map(|line| line.strip_prefix("| `"))
        .filter_map(|row| row.split('`').next())
        .map(str::to_owned)
        .collect()
}

fn assert_listed(file: &str, table: &str, keys: Vec<&'static str>) {
    let listed = table_keys(file, table);
    for key in keys {
        assert!(
            listed.iter().any(|name| name == key),
            "config.md: {file} {table} does not list `{key}`"
        );
    }
}

#[test]
fn config_page_lists_every_security_key() {
    use crate::exception::{ExceptionEntry, SecurityFile, UncoveredEntry};
    assert_listed("security.toml", "top level", SecurityFile::key_names());
    assert_listed(
        "security.toml",
        "`[[exception]]`",
        ExceptionEntry::key_names(),
    );
    assert_listed(
        "security.toml",
        "`[[uncovered]]`",
        UncoveredEntry::key_names(),
    );
}

#[test]
fn config_page_lists_every_license_key() {
    use crate::license_policy::{
        Distribution, FamilyReview, LicenseException, LicenseInventory, LicensesFile, PolicyFile,
        PolicyLists,
    };
    let file = "license.toml";
    assert_listed(file, "top level", LicensesFile::key_names());
    assert_listed(file, "`[policy]`", PolicyFile::key_names());
    assert_listed(file, "`[policy.distributed]`", PolicyLists::key_names());
    assert_listed(
        file,
        "`[policy.families.<family>]`",
        FamilyReview::key_names(),
    );
    assert_listed(file, "`[distribution]`", Distribution::key_names());
    assert_listed(file, "`[[exception]]`", LicenseException::key_names());
    assert_listed(file, "`[[inventory]]`", LicenseInventory::key_names());
}
