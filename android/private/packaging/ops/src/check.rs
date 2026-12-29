use std::env;
use std::fs;
use std::io::{self, Cursor, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_error::tool::{Failure, Outcome, reject, usage};

use crate::util::{Captured, capture, scratch_beside};

const PACKAGE_LIMITS: dx_archive::Limits = dx_archive::Limits {
    max_entries: 1 << 20,
    max_entry_bytes: 4 << 30,
    max_total_bytes: 16 << 30,
};
pub(crate) const PREFIX: &str = "dx-android-check";
const USAGE: &str = "usage: check <bundletool> <package>... [--abi <abi>]...";

#[derive(Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Wants {
    pub abis: Vec<String>,
    pub packages: Vec<PathBuf>,
}

#[inline]
pub fn parse(args: &[String]) -> Result<Wants, String> {
    let mut wants = Wants::default();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        if arg == "--abi" {
            match rest.next() {
                Some(abi) if !abi.is_empty() => wants.abis.push(abi.clone()),
                _ => return Err("--abi needs an ABI name".to_owned()),
            }
        } else if arg.starts_with("--") {
            return Err(format!("unknown argument '{arg}'"));
        } else {
            wants.packages.push(PathBuf::from(arg));
        }
    }
    Ok(wants)
}

#[inline]
#[must_use]
pub fn signature_entry(name: &str) -> bool {
    name.strip_prefix("META-INF/").is_some_and(|file| {
        !file.contains('/')
            && file.rsplit_once('.').is_some_and(|(stem, end)| {
                !stem.is_empty() && ["RSA", "DSA", "EC", "SF"].contains(&end)
            })
    })
}

#[inline]
#[must_use]
pub fn library_abi(name: &str) -> Option<&str> {
    let (abi, file) = name
        .strip_prefix("base/")
        .unwrap_or(name)
        .strip_prefix("lib/")?
        .split_once('/')?;
    (!file.contains('/') && Path::new(file).extension().is_some_and(|end| end == "so"))
        .then_some(abi)
}

#[inline]
#[must_use]
pub fn unresolved<'a>(manifest: &'a str, resources: &str) -> Vec<&'a str> {
    let known: Vec<&str> = resources
        .lines()
        .filter_map(|line| line.split_once(" - "))
        .map(|(id, _)| id)
        .collect();
    manifest
        .split('"')
        .filter(|value| value.len() == 10 && value.starts_with("0x7f"))
        .filter(|id| !known.contains(id))
        .collect()
}

#[inline]
#[must_use]
pub fn entries_intact(package: &Path) -> bool {
    fs::File::open(package).is_ok_and(|file| dx_archive::check_zip(file, PACKAGE_LIMITS).is_ok())
}

fn zip_names(bytes: &[u8]) -> Option<Vec<String>> {
    dx_archive::zip_names(Cursor::new(bytes)).ok()
}

fn scratch() -> Result<tempfile::TempDir, Failure> {
    let root = ["TEST_TMPDIR", "TMPDIR"]
        .iter()
        .find_map(|name| env::var_os(name).filter(|value| !value.is_empty()))
        .ok_or_else(|| usage("TEST_TMPDIR or TMPDIR names the scratch directory"))?;
    scratch_beside(&PathBuf::from(root).join("check"))
        .map_err(|error| usage(format!("cannot create a scratch directory: {error}")))
}

fn check_apk(package: &Path) -> Result<Vec<String>, Failure> {
    let shown = package.display();
    let bytes =
        fs::read(package).map_err(|error| reject(format!("cannot read {shown}: {error}")))?;
    let names = zip_names(&bytes)
        .ok_or_else(|| reject(format!("{shown} is not a readable zip package")))?;
    if !entries_intact(package) {
        return Err(reject(format!("{shown} has corrupt entries")));
    }
    if !names.iter().any(|name| name == "AndroidManifest.xml") {
        return Err(reject(format!("{shown} has no AndroidManifest.xml")));
    }
    if names.iter().any(|name| signature_entry(name)) {
        return Err(reject(format!(
            "{shown} already carries a signature: release signing needs the unsigned package"
        )));
    }
    let marker = b"APK Sig Block 42";
    if bytes.windows(marker.len()).any(|window| window == marker) {
        return Err(reject(format!(
            "{shown} already carries an APK signing block: release signing needs the unsigned package"
        )));
    }
    Ok(names)
}

fn check_aab(bundletool: &Path, package: &Path) -> Result<Vec<String>, Failure> {
    let shown = package.display();
    let work = scratch()?;
    let bundle = format!("--bundle={shown}");
    let run = |args: &[&str]| -> Captured {
        capture(
            Command::new(bundletool)
                .arg(format!(
                    "--jvm_flag=-Djava.io.tmpdir={}",
                    work.path().display()
                ))
                .args(args),
        )
    };
    let validated = run(&["validate", &bundle]);
    if !validated.success() {
        return Err(reject(format!(
            "bundletool validate rejects {shown}: {}",
            validated.why()
        )));
    }
    let manifest = run(&["dump", "manifest", &bundle, "--module=base"]);
    if !manifest.success() {
        return Err(reject(format!(
            "{shown} has no readable base module manifest: {}",
            manifest.why()
        )));
    }
    if !unresolved(&manifest.text, "").is_empty() {
        let resources = run(&["dump", "resources", &bundle]);
        if !resources.success() {
            return Err(reject(format!(
                "{shown} has no readable resources: {}",
                resources.why()
            )));
        }
        let missing = unresolved(&manifest.text, &resources.text);
        if !missing.is_empty() {
            return Err(reject(format!(
                "the manifest of {shown} names resources it does not hold: {}",
                missing.join(", ")
            )));
        }
    }
    let bytes =
        fs::read(package).map_err(|error| reject(format!("cannot read {shown}: {error}")))?;
    zip_names(&bytes).ok_or_else(|| reject(format!("{shown} is not a readable zip bundle")))
}

#[inline]
pub fn missing_abis(packages: &[(&Path, Vec<String>)], abis: &[String]) -> Result<(), String> {
    let held: Vec<(&Path, Vec<&str>)> = packages
        .iter()
        .map(|(path, names)| {
            (
                *path,
                names.iter().filter_map(|name| library_abi(name)).collect(),
            )
        })
        .collect();
    if held.iter().all(|(_, found)| found.is_empty()) {
        return Ok(());
    }
    for (path, found) in &held {
        if let Some(abi) = abis.iter().find(|abi| !found.contains(&abi.as_str())) {
            return Err(format!("{} packages no {abi} library", path.display()));
        }
    }
    Ok(())
}

#[inline]
pub fn run(args: &[String]) -> Outcome {
    let Some((bundletool_arg, rest)) = args.split_first() else {
        return Err(usage(USAGE));
    };
    let wants = parse(rest).map_err(usage)?;
    if wants.packages.is_empty() {
        return Err(usage(USAGE));
    }
    let bundletool = PathBuf::from(bundletool_arg);
    if !bundletool.is_file() {
        return Err(usage(format!("no bundletool at {}", bundletool.display())));
    }
    let mut checked: Vec<(&Path, Vec<String>)> = Vec::new();
    for package in &wants.packages {
        if !package.is_file() {
            return Err(usage(format!("no package at {}", package.display())));
        }
        let names = match package.extension().and_then(|end| end.to_str()) {
            Some("apk") => check_apk(package)?,
            Some("aab") => check_aab(&bundletool, package)?,
            _ => return Err(usage("a package must end in .apk or .aab")),
        };
        checked.push((package, names));
    }
    missing_abis(&checked, &wants.abis).map_err(reject)?;
    for package in &wants.packages {
        drop(writeln!(
            io::stdout(),
            "{PREFIX}: {} is valid",
            package.display()
        ));
    }
    Ok(0)
}
