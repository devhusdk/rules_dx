use dx_digest::sha256_file_hex;
use dx_path_resolve::Resolver;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::ExitCode;

const PINS: &str = "cli/prebuilt/prebuilt.json";

struct Pin {
    fingerprint: String,
    key: String,
    name: String,
    platform: String,
    recipe: String,
    sha256: String,
    unpublished_issue: u64,
}

impl Pin {
    fn unpublished(&self) -> bool {
        self.sha256.is_empty() && self.unpublished_issue != 0
    }
}

fn check(file: &Path, built_key: &str, pin: &Pin) -> Result<(), String> {
    if pin.unpublished() {
        return Ok(());
    }
    let name = file
        .file_name()
        .ok_or_else(|| format!("{}: no file name", file.display()))?
        .to_string_lossy();
    let sha256 = sha256_file_hex(file).map_err(|err| format!("{}: {err}", file.display()))?;
    let mut differences = Vec::new();
    if pin.sha256.is_empty() {
        differences.push(format!(
            "{}: {PINS} pins no file of {} for {}, the source builds {name} with sha256 {sha256}",
            pin.recipe, pin.name, pin.platform
        ));
    } else if sha256 != pin.sha256 {
        differences.push(format!(
            "{name}: the source builds sha256 {sha256}, {PINS} pins sha256 {}",
            pin.sha256
        ));
    }
    finish(&name, built_key, pin, differences)
}

fn check_fingerprint(file: &Path, built_key: &str, pin: &Pin) -> Result<(), String> {
    if pin.unpublished() {
        return Ok(());
    }
    let built = fs::read_to_string(file).map_err(|err| format!("{}: {err}", file.display()))?;
    let built = built.trim();
    let name = &pin.recipe;
    let mut differences = Vec::new();
    if pin.sha256.is_empty() {
        differences.push(format!(
            "{name}: {PINS} pins no file of {} for {}",
            pin.name, pin.platform
        ));
    } else if pin.fingerprint.is_empty() {
        differences.push(format!(
            "{name}: {PINS} pins no fingerprint of {} for {}, the inputs have fingerprint {built}",
            pin.name, pin.platform
        ));
    } else if built != pin.fingerprint {
        differences.push(format!(
            "{name}: the inputs have fingerprint {built}, {PINS} pins fingerprint {}",
            pin.fingerprint
        ));
    }
    finish(name, built_key, pin, differences)
}

fn finish(
    name: &str,
    built_key: &str,
    pin: &Pin,
    mut differences: Vec<String>,
) -> Result<(), String> {
    if !pin.sha256.is_empty() && built_key != pin.key {
        differences.push(format!(
            "{name}: the source has key {built_key}, {PINS} pins key {}",
            pin.key
        ));
    }
    if differences.is_empty() {
        return Ok(());
    }
    differences.push(
        "to pin what this branch builds: gh workflow run prebuilt.yml --ref main -f branch=<branch>".to_owned(),
    );
    Err(differences.join("\n"))
}

fn run() -> Result<(), String> {
    let var = |name: &str| env::var(name).map_err(|err| format!("{name}: {err}"));
    let resolver = Resolver::for_process().map_err(|err| err.to_string())?;
    let pin = Pin {
        fingerprint: env::var("DX_PIN_FINGERPRINT").unwrap_or_default(),
        key: var("DX_PIN_KEY")?,
        name: var("DX_PIN_NAME")?,
        platform: var("DX_PIN_PLATFORM")?,
        recipe: var("DX_PIN_RECIPE")?,
        sha256: var("DX_PIN_SHA256")?,
        unpublished_issue: var("DX_PIN_UNPUBLISHED_ISSUE")?
            .parse()
            .map_err(|err| format!("DX_PIN_UNPUBLISHED_ISSUE: {err}"))?,
    };
    let built_key = var("DX_PIN_BUILT_KEY")?;
    let lookup = |key: &str| resolver.lookup(key).map_err(|err| err.to_string());
    match env::var("DX_PIN_FINGERPRINT_FILE") {
        Ok(key) => check_fingerprint(&lookup(&key)?, &built_key, &pin),
        Err(env::VarError::NotPresent) => check(&lookup(&var("DX_PIN_FILE")?)?, &built_key, &pin),
        Err(err) => Err(format!("DX_PIN_FINGERPRINT_FILE: {err}")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            for line in error.lines() {
                drop(writeln!(io::stderr(), "pin_check: {line}"));
            }
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Pin, check, check_fingerprint};
    use dx_test_scratch::{tempdir, write_file};
    use std::path::Path;

    const NEXT: &str = "to pin what this branch builds: gh workflow run prebuilt.yml --ref main -f branch=<branch>";

    fn pin(sha256: String, key: &str) -> Pin {
        Pin {
            fingerprint: String::new(),
            key: key.to_owned(),
            name: "tool".to_owned(),
            platform: "linux_x86_64".to_owned(),
            recipe: "//tools/prebuilt:tool_linux_x86_64".to_owned(),
            sha256,
            unpublished_issue: 0,
        }
    }

    fn checked_against(built: (&str, &str), pin: &Pin) -> Result<(), String> {
        let dir = tempdir("pin-check");
        write_file(dir.path(), "dx-tool", built.0);
        check(&dir.path().join("dx-tool"), built.1, pin)
    }

    fn checked(built: (&str, &str), pinned: (&str, &str)) -> Result<(), String> {
        checked_against(
            built,
            &pin(dx_digest::sha256_hex(pinned.0.as_bytes()), pinned.1),
        )
    }

    #[test]
    fn the_pinned_file_passes() {
        assert_eq!(checked(("one", ""), ("one", "")), Ok(()));
        assert_eq!(checked(("one", "k"), ("one", "k")), Ok(()));
    }

    #[test]
    fn a_source_that_builds_another_file_fails_with_both_sha256s() {
        let sha256 = |text: &str| dx_digest::sha256_hex(text.as_bytes());
        assert_eq!(
            checked(("two", ""), ("one", "")),
            Err(format!(
                "dx-tool: the source builds sha256 {}, cli/prebuilt/prebuilt.json pins sha256 {}\n{NEXT}",
                sha256("two"),
                sha256("one")
            ))
        );
    }

    #[test]
    fn an_archive_of_the_same_bytes_under_another_key_fails() {
        assert_eq!(
            checked(("one", "new"), ("one", "old")),
            Err(format!(
                "dx-tool: the source has key new, cli/prebuilt/prebuilt.json pins key old\n{NEXT}"
            ))
        );
    }

    #[test]
    fn a_missing_file_fails() {
        assert!(check(Path::new("no/such/file"), "", &pin(String::new(), "")).is_err());
    }

    #[test]
    fn a_recipe_without_a_pin_fails_and_names_itself_and_its_platform() {
        for key in ["", "k"] {
            assert_eq!(
                checked_against(("one", key), &pin(String::new(), "")),
                Err(format!(
                    "//tools/prebuilt:tool_linux_x86_64: cli/prebuilt/prebuilt.json pins no file of tool for linux_x86_64, the source builds dx-tool with sha256 {}\n{NEXT}",
                    dx_digest::sha256_hex(b"one")
                ))
            );
        }
    }

    fn fingerprinted(built: &str, pinned: &str) -> Result<(), String> {
        let dir = tempdir("pin-check");
        write_file(dir.path(), "dx-tool.fingerprint", &format!("{built}\n"));
        let pin = Pin {
            fingerprint: pinned.to_owned(),
            ..pin("sha".to_owned(), "")
        };
        check_fingerprint(&dir.path().join("dx-tool.fingerprint"), "", &pin)
    }

    #[test]
    fn a_fingerprint_passes_only_when_it_is_the_pinned_one() {
        let recipe = "//tools/prebuilt:tool_linux_x86_64";
        assert_eq!(fingerprinted("one", "one"), Ok(()));
        assert_eq!(
            fingerprinted("two", "one"),
            Err(format!(
                "{recipe}: the inputs have fingerprint two, cli/prebuilt/prebuilt.json pins fingerprint one\n{NEXT}"
            ))
        );
        assert_eq!(
            fingerprinted("two", ""),
            Err(format!(
                "{recipe}: cli/prebuilt/prebuilt.json pins no fingerprint of tool for linux_x86_64, the inputs have fingerprint two\n{NEXT}"
            ))
        );
    }
}
