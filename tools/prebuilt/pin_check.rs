use dx_digest::sha256_file_hex;
use dx_path_resolve::Resolver;
use std::env;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::ExitCode;

const PINS: &str = "cli/prebuilt/prebuilt.json";

struct Pin {
    key: String,
    name: String,
    platform: String,
    recipe: String,
    sha256: String,
}

fn check(file: &Path, built_key: &str, pin: &Pin) -> Result<(), String> {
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
    let key = var("DX_PIN_FILE")?;
    let file = Resolver::for_process()
        .and_then(|resolver| resolver.lookup(&key))
        .map_err(|err| err.to_string())?;
    let pin = Pin {
        key: var("DX_PIN_KEY")?,
        name: var("DX_PIN_NAME")?,
        platform: var("DX_PIN_PLATFORM")?,
        recipe: var("DX_PIN_RECIPE")?,
        sha256: var("DX_PIN_SHA256")?,
    };
    check(&file, &var("DX_PIN_BUILT_KEY")?, &pin)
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
    use super::{Pin, check};
    use dx_test_scratch::{tempdir, write_file};
    use std::path::Path;

    const NEXT: &str = "to pin what this branch builds: gh workflow run prebuilt.yml --ref main -f branch=<branch>";

    fn pin(sha256: String, key: &str) -> Pin {
        Pin {
            key: key.to_owned(),
            name: "tool".to_owned(),
            platform: "linux_x86_64".to_owned(),
            recipe: "//tools/prebuilt:tool_linux_x86_64".to_owned(),
            sha256,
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
}
