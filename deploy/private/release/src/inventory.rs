//! Joins the shipped crate graph with license texts into the notice inventory.

extern crate alloc;

use alloc::collections::BTreeMap;
use core::error::Error;
use core::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use dx_atomic_fs::path_io::{self, PathIoError};
use dx_audit::license_expr::Tier;
use dx_audit::license_notice::{NoticeInput, evaluate_notice, notice_fails};
use dx_audit::license_policy::{
    LicenseFinding, LicensePolicy, PolicyProblem, license_exception_covers, load_licenses,
};
use dx_audit::locks::{cargo_licenses, cargo_manifest_license, first_inventory_match};
use dx_audit::notice_manifest::NoticeEntry;
use dx_audit::vuln::LockedPackage;
use dx_ecosystems::Ecosystem;
use dx_error::DxError;
use serde::Deserialize;

use crate::runtimes::{self, RuntimesError, ShippedRuntime};
use crate::{notice_text_sha256, render_notice_manifest};

const SCHEMA: &str = "shipped-inventory/v1";

const SET: &str = "cargo";

const TEXT_NAME: &str = "LICENSE";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct ShippedCrate {
    #[serde(default)]
    texts: Vec<PathBuf>,
    #[serde(rename = "crate")]
    name: String,
    #[serde(default)]
    manifest: Option<PathBuf>,
    label: String,
    version: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShippedDoc {
    crates: Vec<ShippedCrate>,
    #[serde(default)]
    inventory_texts: BTreeMap<String, PathBuf>,
    #[serde(default)]
    runtimes: Vec<ShippedRuntime>,
    schema: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct JoinedCrate {
    license: String,
    name: String,
    version: String,
    words: String,
}

#[derive(Debug)]
pub(crate) enum InventoryError {
    Duplicate {
        first: String,
        name: String,
        second: String,
        version: String,
    },
    EmptyText {
        name: String,
        text: String,
        version: String,
    },
    InventoryLicense {
        inventory: String,
        license: String,
        name: String,
        version: String,
    },
    InventoryTextDigest {
        got: String,
        name: String,
        url: String,
        version: String,
        want: String,
    },
    InventoryTextMissing {
        name: String,
        url: String,
        version: String,
    },
    Io(PathIoError),
    Json(serde_json::Error),
    LockJson(serde_json::Error),
    Manifest(DxError),
    MissingNotice {
        license: String,
        name: String,
        version: String,
    },
    NoCratesTable,
    NoLicense {
        name: String,
        version: String,
    },
    NoManifestLicense {
        label: String,
        name: String,
        version: String,
    },
    Policy(PolicyProblem),
    Read {
        name: String,
        source: PathIoError,
        version: String,
    },
    Runtimes(RuntimesError),
    Schema {
        found: String,
    },
    TextName {
        name: String,
        path: PathBuf,
        version: String,
    },
    TextTwice {
        name: String,
        text: String,
        version: String,
    },
}

impl fmt::Display for InventoryError {
    #[inline]
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(source) => write!(formatter, "inventory: {source}"),
            Self::Schema { found } => {
                write!(
                    formatter,
                    "inventory: schema {}, want {}",
                    quoted(found),
                    quoted(SCHEMA)
                )
            }
            Self::Duplicate {
                first,
                name,
                second,
                version,
            } => write!(
                formatter,
                "inventory: {name}@{version} is listed twice ({first} and {second})"
            ),
            Self::TextName {
                name,
                path,
                version,
            } => write!(
                formatter,
                "inventory: {name}@{version} text {} has no UTF-8 file name",
                path.display()
            ),
            Self::Read {
                name,
                source,
                version,
            } => write!(formatter, "inventory: {name}@{version} {source}"),
            Self::EmptyText {
                name,
                text,
                version,
            } => write!(
                formatter,
                "inventory: {name}@{version} text {text} is empty"
            ),
            Self::TextTwice {
                name,
                text,
                version,
            } => write!(
                formatter,
                "inventory: {name}@{version} lists text {text} twice"
            ),
            Self::NoManifestLicense {
                label,
                name,
                version,
            } => write!(
                formatter,
                "inventory: {name}@{version} ({label}) is not in cargo-bazel-lock.json and its {} declares no license",
                Ecosystem::Cargo.manifest_name()
            ),
            Self::LockJson(source) => {
                write!(formatter, "inventory: cargo-bazel-lock.json: {source}")
            }
            Self::NoCratesTable => {
                formatter.write_str("inventory: cargo-bazel-lock.json has no crates table")
            }
            Self::Policy(source) => write!(formatter, "inventory: {source}"),
            Self::NoLicense { name, version } => write!(
                formatter,
                "inventory: {name}@{version} has no license in cargo-bazel-lock.json"
            ),
            Self::MissingNotice {
                license,
                name,
                version,
            } => write!(
                formatter,
                "inventory: missing-notice-text: {name}@{version} ({license}) ships no LICENSE*/COPYING*/NOTICE* file; add a license.toml [[inventory]] texts entry or exception"
            ),
            Self::InventoryTextMissing { name, url, version } => write!(
                formatter,
                "inventory: {name}@{version} license.toml [[inventory]] text {url} is not among the inventory_texts inputs"
            ),
            Self::InventoryTextDigest {
                got,
                name,
                url,
                version,
                want,
            } => write!(
                formatter,
                "inventory: {name}@{version} license.toml [[inventory]] text {url} has sha256 {got}, want {want}"
            ),
            Self::InventoryLicense {
                inventory,
                license,
                name,
                version,
            } => write!(
                formatter,
                "inventory: {name}@{version} license.toml [[inventory]] license {} differs from the declared license {}",
                quoted(inventory),
                quoted(license)
            ),
            Self::Manifest(source) => write!(formatter, "inventory: {source}"),
            Self::Runtimes(source) => write!(formatter, "{source}"),
            Self::Io(source) => write!(formatter, "{source}"),
        }
    }
}

impl Error for InventoryError {
    #[inline]
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Json(source) | Self::LockJson(source) => Some(source),
            Self::Read {
                name: _name,
                source,
                version: _version,
            } => Some(source),
            Self::Io(source) => Some(source),
            Self::Policy(source) => Some(source),
            Self::Manifest(source) => Some(source),
            Self::Runtimes(source) => Some(source),
            Self::Schema { found: _found } => None,
            Self::Duplicate {
                first: _first,
                name: _name,
                second: _second,
                version: _version,
            } => None,
            Self::TextName {
                name: _name,
                path: _path,
                version: _version,
            } => None,
            Self::EmptyText {
                name: _name,
                text: _text,
                version: _version,
            } => None,
            Self::TextTwice {
                name: _name,
                text: _text,
                version: _version,
            } => None,
            Self::NoManifestLicense {
                label: _label,
                name: _name,
                version: _version,
            } => None,
            Self::NoCratesTable => None,
            Self::NoLicense {
                name: _name,
                version: _version,
            } => None,
            Self::MissingNotice {
                license: _license,
                name: _name,
                version: _version,
            } => None,
            Self::InventoryTextMissing {
                name: _name,
                url: _url,
                version: _version,
            } => None,
            Self::InventoryTextDigest {
                got: _got,
                name: _name,
                url: _url,
                version: _version,
                want: _want,
            } => None,
            Self::InventoryLicense {
                inventory: _inventory,
                license: _license,
                name: _name,
                version: _version,
            } => None,
        }
    }
}

impl From<PathIoError> for InventoryError {
    #[inline]
    fn from(source: PathIoError) -> Self {
        Self::Io(source)
    }
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.escape_debug())
}

fn locked_package(krate: &ShippedCrate) -> LockedPackage {
    LockedPackage {
        name: krate.name.clone(),
        version: krate.version.clone(),
        set: SET.to_owned(),
        is_git: false,
        is_private: false,
        location: None,
        platform: None,
    }
}

fn parse_shipped(text: &str) -> Result<Vec<ShippedCrate>, InventoryError> {
    let doc: ShippedDoc = serde_json::from_str(text).map_err(InventoryError::Json)?;
    if doc.schema != SCHEMA {
        return Err(InventoryError::Schema { found: doc.schema });
    }
    let mut crates = doc.crates;
    crates.sort_by(|left, right| (&left.name, &left.version).cmp(&(&right.name, &right.version)));
    for pair in crates.windows(2) {
        if let (Some(first), Some(second)) = (pair.first(), pair.get(1))
            && (&first.name, &first.version) == (&second.name, &second.version)
        {
            return Err(InventoryError::Duplicate {
                name: first.name.clone(),
                version: first.version.clone(),
                first: first.label.clone(),
                second: second.label.clone(),
            });
        }
    }
    Ok(crates)
}

fn parse_shipped_runtimes(text: &str) -> Result<Vec<ShippedRuntime>, InventoryError> {
    let doc: ShippedDoc = serde_json::from_str(text).map_err(InventoryError::Json)?;
    Ok(doc.runtimes)
}

fn parse_shipped_inventory_texts(text: &str) -> Result<BTreeMap<String, PathBuf>, InventoryError> {
    let doc: ShippedDoc = serde_json::from_str(text).map_err(InventoryError::Json)?;
    Ok(doc.inventory_texts)
}

fn text_path(name: &str, version: &str) -> String {
    format!("{SET}/{name}-{version}/{TEXT_NAME}")
}

fn crate_words(krate: &ShippedCrate, license: &str, texts: &[(String, String)]) -> String {
    if texts.is_empty() {
        return format!(
            "{} {} ships no license text; declared license: {license}\n",
            krate.name, krate.version
        );
    }
    let mut out = String::new();
    for (index, section) in texts.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        out.push_str("--- ");
        out.push_str(&section.0);
        out.push_str(" ---\n");
        out.push_str(section.1.trim_end_matches('\n'));
        out.push('\n');
    }
    out
}

fn read_crate_texts(krate: &ShippedCrate) -> Result<Vec<(String, String)>, InventoryError> {
    let mut texts = BTreeMap::new();
    for path in &krate.texts {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| InventoryError::TextName {
                name: krate.name.clone(),
                version: krate.version.clone(),
                path: path.clone(),
            })?
            .to_owned();
        let words = path_io::read_to_string(path).map_err(|source| read_error(krate, source))?;
        if words.trim().is_empty() {
            return Err(InventoryError::EmptyText {
                name: krate.name.clone(),
                version: krate.version.clone(),
                text: name,
            });
        }
        if texts.insert(name.clone(), words).is_some() {
            return Err(InventoryError::TextTwice {
                name: krate.name.clone(),
                version: krate.version.clone(),
                text: name,
            });
        }
    }
    Ok(texts.into_iter().collect())
}

fn read_inventory_texts(
    krate: &ShippedCrate,
    license: &str,
    policy: &LicensePolicy,
    fetched: &BTreeMap<String, PathBuf>,
) -> Result<Vec<(String, String)>, InventoryError> {
    let package = locked_package(krate);
    let Some(entry) = first_inventory_match(&package, &policy.inventory) else {
        return Ok(Vec::new());
    };
    if entry.texts.is_empty() {
        return Ok(Vec::new());
    }
    if entry.license != license {
        return Err(InventoryError::InventoryLicense {
            name: krate.name.clone(),
            version: krate.version.clone(),
            license: license.to_owned(),
            inventory: entry.license.clone(),
        });
    }
    let mut texts = Vec::with_capacity(entry.texts.len().saturating_add(1));
    if !entry.copyright.is_empty() {
        texts.push(("Copyright".to_owned(), entry.copyright.join("\n")));
    }
    for text in &entry.texts {
        let path =
            fetched
                .get(&text.sha256)
                .ok_or_else(|| InventoryError::InventoryTextMissing {
                    name: krate.name.clone(),
                    version: krate.version.clone(),
                    url: text.url.clone(),
                })?;
        let bytes = path_io::read(path).map_err(|source| read_error(krate, source))?;
        let got = dx_digest::sha256_hex(&bytes);
        if got != text.sha256 {
            return Err(InventoryError::InventoryTextDigest {
                name: krate.name.clone(),
                version: krate.version.clone(),
                url: text.url.clone(),
                want: text.sha256.clone(),
                got,
            });
        }
        let words = String::from_utf8_lossy(&bytes).into_owned();
        if words.trim().is_empty() {
            return Err(InventoryError::EmptyText {
                name: krate.name.clone(),
                version: krate.version.clone(),
                text: text.url.clone(),
            });
        }
        texts.push((format!("{} ({})", text.file_name(), text.url), words));
    }
    Ok(texts)
}

fn read_error(krate: &ShippedCrate, source: PathIoError) -> InventoryError {
    InventoryError::Read {
        name: krate.name.clone(),
        version: krate.version.clone(),
        source,
    }
}

fn approved(policy: &LicensePolicy, joined: &JoinedCrate) -> bool {
    let finding = LicenseFinding {
        package: joined.name.clone(),
        set: SET.to_owned(),
        license: joined.license.clone(),
        version: joined.version.clone(),
    };
    policy
        .exceptions
        .iter()
        .any(|exception| license_exception_covers(exception, &finding))
}

fn manifest_license(krate: &ShippedCrate) -> Result<String, InventoryError> {
    let missing = || InventoryError::NoManifestLicense {
        name: krate.name.clone(),
        version: krate.version.clone(),
        label: krate.label.clone(),
    };
    let path = krate.manifest.as_ref().ok_or_else(missing)?;
    let text = path_io::read_to_string(path).map_err(|source| read_error(krate, source))?;
    cargo_manifest_license(&text).ok_or_else(missing)
}

fn join(
    crates: &[ShippedCrate],
    lock_text: &str,
    licenses_toml: &str,
    fetched: &BTreeMap<String, PathBuf>,
) -> Result<Vec<JoinedCrate>, InventoryError> {
    let lock: serde_json::Value =
        serde_json::from_str(lock_text).map_err(InventoryError::LockJson)?;
    let locked = lock
        .get("crates")
        .and_then(serde_json::Value::as_object)
        .ok_or(InventoryError::NoCratesTable)?;
    let policy = load_licenses(Some(licenses_toml)).map_err(InventoryError::Policy)?;
    let packages: Vec<LockedPackage> = crates.iter().map(locked_package).collect();
    let licensed_all = cargo_licenses(lock_text, &packages);
    let mut joined = Vec::with_capacity(crates.len());
    for (krate, licensed) in crates.iter().zip(licensed_all) {
        let license = if locked.contains_key(&format!("{} {}", krate.name, krate.version)) {
            licensed.license
        } else {
            manifest_license(krate)?
        };
        if license == "UNKNOWN" {
            return Err(InventoryError::NoLicense {
                name: krate.name.clone(),
                version: krate.version.clone(),
            });
        }
        let mut texts = read_crate_texts(krate)?;
        if texts.is_empty() {
            texts = read_inventory_texts(krate, &license, &policy, fetched)?;
        }
        let entry = JoinedCrate {
            name: krate.name.clone(),
            version: krate.version.clone(),
            words: crate_words(krate, &license, &texts),
            license,
        };
        let input = NoticeInput {
            package: entry.name.clone(),
            license: entry.license.clone(),
            text_present: !texts.is_empty(),
        };
        let tier = Tier::Distributed;
        let outcome = evaluate_notice(&input, tier, &|name: &str| {
            name == entry.license && approved(&policy, &entry)
        });
        if notice_fails(outcome, tier) {
            return Err(InventoryError::MissingNotice {
                name: entry.name,
                version: entry.version,
                license: entry.license,
            });
        }
        joined.push(entry);
    }
    Ok(joined)
}

fn render_manifest(joined: &[JoinedCrate]) -> Result<String, InventoryError> {
    let entries: Vec<NoticeEntry> = joined
        .iter()
        .map(|entry| NoticeEntry {
            package: entry.name.clone(),
            set: SET.to_owned(),
            version: entry.version.clone(),
            license: entry.license.clone(),
            text_path: text_path(&entry.name, &entry.version),
            text_sha256: notice_text_sha256(&entry.words),
        })
        .collect();
    render_notice_manifest(
        "Generated by release_tool inventory from the shipped crate graph; do not edit.",
        &entries,
    )
    .map_err(InventoryError::Manifest)
}

pub(crate) fn write_inventory(
    shipped: &Path,
    lock: &Path,
    licenses: &Path,
    manifest: &Path,
    texts: &Path,
    runtimes_out: Option<&Path>,
) -> Result<(), InventoryError> {
    let shipped_text = path_io::read_to_string(shipped)?;
    let crates = parse_shipped(&shipped_text)?;
    if let Some(out) = runtimes_out {
        let shipped_runtimes = parse_shipped_runtimes(&shipped_text)?;
        let records = runtimes::build(&shipped_runtimes).map_err(InventoryError::Runtimes)?;
        write_file(out, runtimes::render_records(&records).as_bytes())?;
    }
    let joined = join(
        &crates,
        &path_io::read_to_string(lock)?,
        &path_io::read_to_string(licenses)?,
        &parse_shipped_inventory_texts(&shipped_text)?,
    )?;
    for entry in &joined {
        let path = texts.join(text_path(&entry.name, &entry.version));
        path_io::create_dir_all(path.parent().unwrap_or(texts))?;
        write_file(&path, entry.words.as_bytes())?;
    }
    write_file(manifest, render_manifest(&joined)?.as_bytes())
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), InventoryError> {
    fs::write(path, bytes).map_err(|source| {
        InventoryError::Io(PathIoError::Write {
            path: path.to_path_buf(),
            source,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCK: &str = r#"{"crates": {
        "alpha 1.0.0": {"license": "MIT OR Apache-2.0"},
        "beta 2.0.0": {"license": "MIT"},
        "gamma 0.1.0": {"license": "Unicode-3.0"},
        "nolicense 0.1.0": {"license": ""}
    }}"#;

    fn cargo_hub() -> &'static str {
        dx_families::hub("cargo")
            .expect("setup.hubs entry cargo")
            .hub
            .as_str()
    }

    fn shipped(name: &str, version: &str, texts: Vec<PathBuf>) -> ShippedCrate {
        ShippedCrate {
            name: name.to_owned(),
            version: version.to_owned(),
            label: format!("@{}//:{name}", cargo_hub()),
            texts,
            manifest: None,
        }
    }

    fn text(dir: &Path, rel: &str, words: &str) -> PathBuf {
        let path = dir.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        fs::write(&path, words).expect("text");
        path
    }

    #[test]
    fn shipped_doc_parses_sorted_and_rejects_drift() {
        let doc = r#"{"schema":"shipped-inventory/v1","crates":[
            {"crate":"beta","version":"2.0.0","label":"@b//:beta","texts":["b/LICENSE"]},
            {"crate":"alpha","version":"1.0.0","label":"@a//:alpha"}]}"#;
        let crates = parse_shipped(doc).expect("parses");
        assert_eq!(crates[0].name, "alpha");
        assert_eq!(crates[0].texts, [] as [std::path::PathBuf; 0]);
        assert_eq!(crates[1].texts, vec![PathBuf::from("b/LICENSE")]);

        let wrong = r#"{"schema":"shipped-inventory/v0","crates":[]}"#;
        let error = parse_shipped(wrong).expect_err("schema");
        assert!(
            matches!(error, InventoryError::Schema { found: _ }),
            "{error:?}"
        );
        assert_eq!(
            error.to_string(),
            "inventory: schema \"shipped-inventory/v0\", want \"shipped-inventory/v1\""
        );
        let error_second =
            parse_shipped("{\"schema\":\"shipped-inventory/v1\",\"crates\":[],\"x\":1}")
                .expect_err("unknown field");
        assert!(
            matches!(error_second, InventoryError::Json(_)),
            "{error_second:?}"
        );
        assert!(
            error_second
                .to_string()
                .starts_with("inventory: unknown field"),
            "{error_second}"
        );
        let twice = r#"{"schema":"shipped-inventory/v1","crates":[
            {"crate":"a","version":"1","label":"@x//:a"},
            {"crate":"a","version":"1","label":"@y//:a"}]}"#;
        let error_third = parse_shipped(twice).expect_err("twice");
        assert!(
            matches!(
                error_third,
                InventoryError::Duplicate {
                    first: _,
                    name: _,
                    second: _,
                    version: _
                }
            ),
            "{error_third:?}"
        );
        assert_eq!(
            error_third.to_string(),
            "inventory: a@1 is listed twice (@x//:a and @y//:a)"
        );
    }

    #[test]
    fn join_reads_licenses_and_renders_exact_manifest() {
        let dir = tempfile::tempdir().expect("tempdir");
        let crates = vec![
            shipped(
                "alpha",
                "1.0.0",
                vec![
                    text(dir.path(), "a/LICENSE-MIT", "MIT words\n\n"),
                    text(dir.path(), "a/LICENSE-APACHE", "Apache words"),
                ],
            ),
            shipped("gamma", "0.1.0", vec![]),
        ];
        let joined = join(&crates, LOCK, "", &BTreeMap::new()).expect("joins");
        assert_eq!(
            joined[0].words,
            "--- LICENSE-APACHE ---\nApache words\n\n--- LICENSE-MIT ---\nMIT words\n"
        );
        assert_eq!(
            joined[1].words,
            "gamma 0.1.0 ships no license text; declared license: Unicode-3.0\n"
        );
        let manifest = render_manifest(&joined).expect("renders");
        let want = format!(
            "# Generated by release_tool inventory from the shipped crate graph; do not edit.\n\
             alpha|cargo|1.0.0|MIT OR Apache-2.0|cargo/alpha-1.0.0/LICENSE|{}\n\
             gamma|cargo|0.1.0|Unicode-3.0|cargo/gamma-0.1.0/LICENSE|{}\n",
            notice_text_sha256(&joined[0].words),
            notice_text_sha256(&joined[1].words)
        );
        assert_eq!(manifest, want);
        assert_eq!(
            crate::parse_notice_manifest(&manifest)
                .expect("notice manifest")
                .len(),
            2
        );
    }

    #[test]
    fn same_basename_in_two_crates_stays_per_crate() {
        let dir = tempfile::tempdir().expect("tempdir");
        let crates = [
            shipped(
                "alpha",
                "1.0.0",
                vec![text(dir.path(), "a/LICENSE", "alpha words")],
            ),
            shipped(
                "beta",
                "2.0.0",
                vec![text(dir.path(), "b/LICENSE", "beta words")],
            ),
        ];
        let shipped_json = dir.path().join("shipped.json");
        let doc = serde_json::json!({
            "schema": SCHEMA,
            "crates": crates.iter().map(|krate| serde_json::json!({
                "crate": krate.name,
                "version": krate.version,
                "label": krate.label,
                "texts": krate.texts,
            })).collect::<Vec<_>>(),
        });
        fs::write(&shipped_json, doc.to_string()).expect("shipped");
        let lock = text(dir.path(), "lock.json", LOCK);
        let licenses = text(dir.path(), "license.toml", "\n");
        let manifest = dir.path().join("manifest.txt");
        let texts = dir.path().join("out");
        write_inventory(&shipped_json, &lock, &licenses, &manifest, &texts, None).expect("writes");
        let text_files = vec![
            texts.join("cargo/alpha-1.0.0/LICENSE"),
            texts.join("cargo/beta-2.0.0/LICENSE"),
        ];
        assert_eq!(
            fs::read_to_string(&text_files[0]).expect("alpha"),
            "--- LICENSE ---\nalpha words\n"
        );
        let notice = dir.path().join("NOTICE");
        crate::write_notice(&manifest, &notice, "//demo:root", &text_files, None).expect("notice");
        let words = fs::read_to_string(&notice).expect("notice text");
        assert!(words.contains(
            "=== alpha 1.0.0 (MIT OR Apache-2.0) [cargo] ===\n--- LICENSE ---\nalpha words\n"
        ));
        assert!(words.contains("=== beta 2.0.0 (MIT) [cargo] ===\n--- LICENSE ---\nbeta words\n"));
        assert!(
            crate::notice_verify_files(&notice, &manifest, &text_files)
                .expect("verifies")
                .starts_with("notice OK")
        );
    }

    #[test]
    fn runtimes_reach_the_records_and_the_verified_notice() {
        let dir = tempfile::tempdir().expect("tempdir");
        let lib = text(dir.path(), "vc/vcruntime.dll", "runtime bytes");
        let notice_file = text(dir.path(), "vc/NOTICE", "Runtime words.\n");
        let doc = serde_json::json!({
            "schema": SCHEMA,
            "crates": [{
                "crate": "alpha",
                "version": "1.0.0",
                "label": "@a//:alpha",
                "texts": [text(dir.path(), "a/LICENSE", "alpha words")],
            }],
            "runtimes": [
                {"name": "vc", "version": "14", "redistribution": "app_local",
                 "source": "msvc", "files": [lib], "notice": notice_file},
                {"name": "libc", "version": "2.31", "redistribution": "os_supplied",
                 "source": "host"},
            ],
        });
        let shipped_json = text(dir.path(), "shipped.json", &doc.to_string());
        let lock = text(dir.path(), "lock.json", LOCK);
        let licenses = text(dir.path(), "license.toml", "\n");
        let manifest = dir.path().join("manifest.txt");
        let texts = dir.path().join("out");
        let records = dir.path().join("runtimes.json");
        write_inventory(
            &shipped_json,
            &lock,
            &licenses,
            &manifest,
            &texts,
            Some(&records),
        )
        .expect("writes");
        let read = runtimes::read_records(&records).expect("records");
        assert_eq!(read[0].name, "libc");
        assert_eq!(
            read[1].files[0].sha256,
            dx_digest::sha256_hex(b"runtime bytes")
        );
        let text_files = vec![texts.join("cargo/alpha-1.0.0/LICENSE")];
        let notice = dir.path().join("NOTICE");
        crate::write_notice(
            &manifest,
            &notice,
            "//demo:root",
            &text_files,
            Some(&records),
        )
        .expect("notice");
        let words = fs::read_to_string(&notice).expect("notice text");
        assert!(words.ends_with(
            "=== native runtimes ===\nlibc 2.31 (os_supplied)\n=== vc 14 (app_local) [runtime] ===\nRuntime words.\n"
        ));
        assert!(
            crate::notice_verify_files(&notice, &manifest, &text_files)
                .expect("verifies")
                .starts_with("notice OK")
        );
    }

    #[test]
    fn join_fails_closed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing_license = format!(
            "inventory: missing@9.9.9 (@{}//:missing) is not in cargo-bazel-lock.json and its {} declares no license",
            cargo_hub(),
            Ecosystem::Cargo.manifest_name()
        );
        let cases = [
            (
                shipped("missing", "9.9.9", vec![]),
                missing_license.as_str(),
            ),
            (
                shipped("nolicense", "0.1.0", vec![]),
                "inventory: nolicense@0.1.0 has no license in cargo-bazel-lock.json",
            ),
            (
                shipped("beta", "2.0.0", vec![]),
                "inventory: missing-notice-text: beta@2.0.0 (MIT) ships no LICENSE*/COPYING*/NOTICE* file; add a license.toml [[inventory]] texts entry or exception",
            ),
            (
                shipped("beta", "2.0.0", vec![text(dir.path(), "e/LICENSE", " \n")]),
                "inventory: beta@2.0.0 text LICENSE is empty",
            ),
            (
                shipped("beta", "2.0.0", vec![dir.path().join("absent/LICENSE")]),
                "inventory: beta@2.0.0 cannot read",
            ),
            (
                shipped("beta", "2.0.0", vec![PathBuf::from("/")]),
                "inventory: beta@2.0.0 text / has no UTF-8 file name",
            ),
            (
                shipped(
                    "beta",
                    "2.0.0",
                    vec![
                        text(dir.path(), "x/LICENSE", "x"),
                        text(dir.path(), "y/LICENSE", "y"),
                    ],
                ),
                "inventory: beta@2.0.0 lists text LICENSE twice",
            ),
        ];
        for (krate, want) in cases {
            let error = join(&[krate], LOCK, "", &BTreeMap::new())
                .expect_err(want)
                .to_string();
            assert!(error.starts_with(want), "{error}");
        }
        let error = join(&[], "not json", "", &BTreeMap::new()).expect_err("lock json");
        assert!(matches!(error, InventoryError::LockJson(_)), "{error:?}");
        assert_eq!(
            error.to_string(),
            "inventory: cargo-bazel-lock.json: expected ident at line 1 column 2"
        );
        let error_second = join(&[], "{}", "", &BTreeMap::new()).expect_err("no crates");
        assert!(
            matches!(error_second, InventoryError::NoCratesTable),
            "{error_second:?}"
        );
        assert_eq!(
            error_second.to_string(),
            "inventory: cargo-bazel-lock.json has no crates table"
        );
        let error_third = join(&[], LOCK, "[policy\n", &BTreeMap::new()).expect_err("bad toml");
        assert!(
            matches!(error_third, InventoryError::Policy(_)),
            "{error_third:?}"
        );
        assert!(
            error_third
                .to_string()
                .starts_with("inventory: invalid license.toml"),
            "{error_third}"
        );
    }

    #[test]
    fn crates_outside_the_lockfile_read_their_cargo_toml() {
        let manifest = Ecosystem::Cargo.manifest_name();
        let dir = tempfile::tempdir().expect("tempdir");
        let mut krate = shipped(
            "bytes",
            "1.7.1",
            vec![text(dir.path(), "b/LICENSE", "bytes words")],
        );
        krate.manifest = Some(text(
            dir.path(),
            &format!("b/{manifest}"),
            "[package]\nname = \"bytes\"\nlicense = \"MIT\"\n",
        ));
        let joined = join(&[krate.clone()], LOCK, "", &BTreeMap::new()).expect("joins");
        assert_eq!(joined[0].license, "MIT");

        krate.manifest = Some(text(dir.path(), &format!("c/{manifest}"), "[package]\n"));
        let error = join(&[krate.clone()], LOCK, "", &BTreeMap::new()).expect_err("no license");
        assert!(
            matches!(
                error,
                InventoryError::NoManifestLicense {
                    label: _,
                    name: _,
                    version: _
                }
            ),
            "{error:?}"
        );
        assert_eq!(
            error.to_string(),
            format!(
                "inventory: bytes@1.7.1 (@{}//:bytes) is not in cargo-bazel-lock.json and its {manifest} declares no license",
                cargo_hub()
            )
        );
        krate.manifest = Some(dir.path().join("absent").join(manifest));
        let error_fourth = join(&[krate], LOCK, "", &BTreeMap::new()).expect_err("unreadable");
        assert!(
            matches!(
                error_fourth,
                InventoryError::Read {
                    name: _,
                    source: _,
                    version: _
                }
            ),
            "{error_fourth:?}"
        );
        assert!(
            error_fourth
                .to_string()
                .starts_with("inventory: bytes@1.7.1 cannot read"),
            "{error_fourth}"
        );
    }

    #[test]
    fn licenses_toml_exception_approves_missing_words() {
        let policy = r#"schema_version = 1

[[exception]]
package = "beta"
set = "cargo"
license = "MIT"
versions = "=2.0.0"
reason = "upstream ships no LICENSE file"
expires = "2099-01-01"
"#;
        let joined = join(
            &[shipped("beta", "2.0.0", vec![])],
            LOCK,
            policy,
            &BTreeMap::new(),
        )
        .expect("approved");
        assert_eq!(
            joined[0].words,
            "beta 2.0.0 ships no license text; declared license: MIT\n"
        );
        let other = policy.replace("\"beta\"", "\"alpha\"");
        drop(
            join(
                &[shipped("beta", "2.0.0", vec![])],
                LOCK,
                &other,
                &BTreeMap::new(),
            )
            .expect_err("another package is excepted"),
        );
    }

    fn inventory_policy(words: &[&str]) -> String {
        let texts: Vec<String> = words
            .iter()
            .enumerate()
            .map(|(index, item)| {
                format!(
                    "{{ url = \"https://example.com/beta/LICENSE-{index}\", sha256 = \"{}\" }}",
                    dx_digest::sha256_hex(item.as_bytes())
                )
            })
            .collect();
        format!(
            "schema_version = 1\n\n[[inventory]]\npackage = \"beta\"\nset = \"cargo\"\nlicense = \"MIT\"\nversions = \"=2.0.0\"\ncopyright = [\"Copyright Beta\"]\ntexts = [{}]\n",
            texts.join(", ")
        )
    }

    fn sections(words: &str) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for line in words.lines() {
            if let Some(header) = line
                .strip_prefix("--- ")
                .and_then(|rest| rest.strip_suffix(" ---"))
            {
                out.push((header.to_owned(), String::new()));
                continue;
            }
            if let Some(section) = out.last_mut() {
                section.1.push_str(line);
            }
        }
        out
    }

    fn fetched(dir: &Path, words: &[&str]) -> BTreeMap<String, PathBuf> {
        words
            .iter()
            .map(|item| {
                let sha256 = dx_digest::sha256_hex(item.as_bytes());
                let path = text(dir, &format!("fetched/{sha256}"), item);
                (sha256, path)
            })
            .collect()
    }

    #[test]
    fn licenses_toml_inventory_texts_supply_words() {
        let dir = tempfile::tempdir().expect("tempdir");
        let words = ["mit words\n", "apache words\n"];
        let policy = inventory_policy(&words);
        let texts = fetched(dir.path(), &words);
        let beta = || shipped("beta", "2.0.0", vec![]);
        let joined = join(&[beta()], LOCK, &policy, &texts).expect("fetched");
        assert_eq!(
            sections(&joined[0].words),
            [
                ("Copyright".to_owned(), "Copyright Beta".to_owned()),
                (
                    "LICENSE-0 (https://example.com/beta/LICENSE-0)".to_owned(),
                    "mit words".to_owned()
                ),
                (
                    "LICENSE-1 (https://example.com/beta/LICENSE-1)".to_owned(),
                    "apache words".to_owned()
                ),
            ]
        );

        let error = join(&[beta()], LOCK, &policy, &BTreeMap::new()).expect_err("not fetched");
        assert!(
            matches!(
                error,
                InventoryError::InventoryTextMissing {
                    name: _,
                    url: _,
                    version: _
                }
            ),
            "{error:?}"
        );
        assert_eq!(
            error.to_string(),
            "inventory: beta@2.0.0 license.toml [[inventory]] text https://example.com/beta/LICENSE-0 is not among the inventory_texts inputs"
        );

        let tampered: BTreeMap<String, PathBuf> = texts
            .keys()
            .map(|sha256| {
                (
                    sha256.clone(),
                    text(dir.path(), &format!("tampered/{sha256}"), "other words\n"),
                )
            })
            .collect();
        let error_second = join(&[beta()], LOCK, &policy, &tampered).expect_err("wrong sha256");
        assert!(
            matches!(
                error_second,
                InventoryError::InventoryTextDigest {
                    got: _,
                    name: _,
                    url: _,
                    version: _,
                    want: _
                }
            ),
            "{error_second:?}"
        );

        let other = policy.replace("license = \"MIT\"", "license = \"Apache-2.0\"");
        let error_third = join(&[beta()], LOCK, &other, &texts).expect_err("license mismatch");
        assert!(
            matches!(
                error_third,
                InventoryError::InventoryLicense {
                    inventory: _,
                    license: _,
                    name: _,
                    version: _
                }
            ),
            "{error_third:?}"
        );
        assert_eq!(
            error_third.to_string(),
            "inventory: beta@2.0.0 license.toml [[inventory]] license \"Apache-2.0\" differs from the declared license \"MIT\""
        );

        let blank = [" \n"];
        let error_fourth = join(
            &[beta()],
            LOCK,
            &inventory_policy(&blank),
            &fetched(dir.path(), &blank),
        )
        .expect_err("blank");
        assert!(
            matches!(
                error_fourth,
                InventoryError::EmptyText {
                    name: _,
                    text: _,
                    version: _
                }
            ),
            "{error_fourth:?}"
        );

        let other_second = policy.replace("=2.0.0", "=9.9.9");
        let error_fifth = join(&[beta()], LOCK, &other_second, &texts).expect_err("other version");
        assert!(
            matches!(
                error_fifth,
                InventoryError::MissingNotice {
                    license: _,
                    name: _,
                    version: _
                }
            ),
            "{error_fifth:?}"
        );

        let own = shipped(
            "beta",
            "2.0.0",
            vec![text(dir.path(), "own/COPYING", "own words")],
        );
        let joined_second = join(&[own], LOCK, &policy, &texts).expect("own texts");
        assert_eq!(joined_second[0].words, "--- COPYING ---\nown words\n");
    }

    #[test]
    fn write_inventory_reads_fetched_texts() {
        let dir = tempfile::tempdir().expect("tempdir");
        let words = ["beta words"];
        let doc = serde_json::json!({
            "schema": SCHEMA,
            "crates": [{"crate": "beta", "version": "2.0.0", "label": "@b//:beta"}],
            "inventory_texts": fetched(dir.path(), &words),
        });
        let shipped_json = text(dir.path(), "shipped.json", &doc.to_string());
        let lock = text(dir.path(), "lock.json", LOCK);
        let licenses = text(dir.path(), "license.toml", &inventory_policy(&words));
        let manifest = dir.path().join("manifest.txt");
        let texts = dir.path().join("out");
        write_inventory(&shipped_json, &lock, &licenses, &manifest, &texts, None).expect("writes");
        let written = fs::read_to_string(texts.join("cargo/beta-2.0.0/LICENSE")).expect("beta");
        assert_eq!(
            sections(&written),
            [
                ("Copyright".to_owned(), "Copyright Beta".to_owned()),
                (
                    "LICENSE-0 (https://example.com/beta/LICENSE-0)".to_owned(),
                    "beta words".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn write_inventory_reports_io_and_join_errors() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("missing.json");
        let out = dir.path().join("m.txt");
        let error = write_inventory(&missing, &missing, &missing, &out, dir.path(), None)
            .expect_err("missing");
        assert!(matches!(error, InventoryError::Io(_)), "{error:?}");
        assert!(error.to_string().starts_with("cannot read "), "{error}");
        let bad = text(dir.path(), "bad.json", "{}");
        let error_second =
            write_inventory(&bad, &bad, &bad, &out, dir.path(), None).expect_err("bad");
        assert!(
            matches!(error_second, InventoryError::Json(_)),
            "{error_second:?}"
        );
        let shipped_json = text(
            dir.path(),
            "s.json",
            r#"{"schema":"shipped-inventory/v1","crates":[{"crate":"zeta","version":"1","label":"@z//:zeta"}]}"#,
        );
        let lock = text(dir.path(), "lock.json", LOCK);
        let error_third = write_inventory(&shipped_json, &lock, &lock, &out, dir.path(), None)
            .expect_err("lock as license.toml");
        assert!(
            matches!(error_third, InventoryError::Policy(_)),
            "{error_third:?}"
        );
        let licenses = text(dir.path(), "license.toml", "");
        let error_fourth = write_inventory(&shipped_json, &lock, &licenses, &out, dir.path(), None)
            .expect_err("not in lock");
        assert!(
            matches!(
                error_fourth,
                InventoryError::NoManifestLicense {
                    label: _,
                    name: _,
                    version: _
                }
            ),
            "{error_fourth:?}"
        );
    }

    #[test]
    fn render_manifest_reports_fields_the_manifest_cannot_hold() {
        let krate = |version: &str, license: &str| JoinedCrate {
            name: "alpha".to_owned(),
            version: version.to_owned(),
            license: license.to_owned(),
            words: "words\n".to_owned(),
        };
        let error = render_manifest(&[krate("1.0.0", "MIT|Apache-2.0")]).expect_err("separator");
        assert!(matches!(error, InventoryError::Manifest(_)), "{error:?}");
        assert_eq!(
            error.to_string(),
            "inventory: notice manifest: license \"MIT|Apache-2.0\" of alpha@1.0.0 must not contain '|'"
        );
        let err = render_manifest(&[krate("1.0.0\n", "MIT")])
            .expect_err("newline in version")
            .to_string();
        assert!(err.contains("must not contain '\\n'"), "{err}");
    }
}
