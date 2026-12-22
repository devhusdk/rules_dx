use super::{Newest, version_of};
use crate::discover::Fetch;
use alloc::collections::BTreeMap;
use dx_error::DxError;
use serde_json::Value;

const SNAPSHOT: &str = "https://snapshot.ubuntu.com/ubuntu";

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

struct Deb<'index> {
    file: &'index str,
    sha256: &'index str,
}

pub(super) fn suite(pins: &Value) -> Option<&str> {
    pins.get("suite").and_then(Value::as_str)
}

pub(super) fn latest(pins: &Value, suite: &str, fetch: &dyn Fetch) -> Result<Newest, DxError> {
    let current = version_of(pins)?;
    let newest = newest_snapshot(suite, fetch)?;
    let moved = move_packages(pins, suite, &newest, fetch)?;
    let version = if moved.get("packages") == pins.get("packages") {
        current.to_owned()
    } else {
        newest
    };
    Ok(Newest {
        published: snapshot_day(&version),
        version,
    })
}

pub(super) fn rewrite(
    pins: &Value,
    suite: &str,
    snapshot: &str,
    fetch: &dyn Fetch,
) -> Result<Option<Value>, DxError> {
    if version_of(pins)? == snapshot {
        return Ok(None);
    }
    let newest = newest_snapshot(suite, fetch)?;
    if snapshot > newest.as_str() {
        return Err(DxError::failure(format!(
            "{snapshot} is later than {newest}, the newest snapshot of {suite}"
        )));
    }
    let mut moved = move_packages(pins, suite, snapshot, fetch)?;
    if let Some(version) = moved.get_mut("version") {
        *version = Value::String(snapshot.to_owned());
    }
    Ok(Some(moved))
}

fn newest_snapshot(suite: &str, fetch: &dyn Fetch) -> Result<String, DxError> {
    let url = format!("{SNAPSHOT}/dists/{suite}-updates/Release");
    fetch
        .get(&url)?
        .lines()
        .find_map(|line| line.strip_prefix("Date: "))
        .and_then(snapshot_id)
        .ok_or_else(|| DxError::failure(format!("{url} names no date")))
}

fn snapshot_id(date: &str) -> Option<String> {
    let parts: Vec<&str> = date.split_ascii_whitespace().collect();
    let [_, day, month, year, time, "UTC"] = *parts.as_slice() else {
        return None;
    };
    let number = MONTHS
        .iter()
        .position(|name| *name == month)?
        .checked_add(1)?;
    Some(format!("{year}{number:02}{day}T{}Z", time.replace(':', "")))
}

fn snapshot_day(snapshot: &str) -> Option<String> {
    let (year, rest) = snapshot.split_at_checked(4)?;
    let (month, day) = rest.get(..4)?.split_at_checked(2)?;
    Some(format!("{year}-{month}-{day}"))
}

fn move_packages(
    pins: &Value,
    suite: &str,
    snapshot: &str,
    fetch: &dyn Fetch,
) -> Result<Value, DxError> {
    let mut moved = pins.clone();
    let cells = moved
        .get_mut("packages")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| DxError::failure("pins.json has no packages"))?;
    for (cell, packages) in cells {
        let arch = match cell.as_str() {
            "linux_arm64" => "arm64",
            "linux_x86_64" => "amd64",
            other => {
                return Err(DxError::failure(format!(
                    "Ubuntu has no architecture for {other}"
                )));
            }
        };
        let index = |pocket: &str| {
            fetch.get_gzip(&format!(
                "{SNAPSHOT}/{snapshot}/dists/{pocket}/main/binary-{arch}/Packages.gz"
            ))
        };
        let released = index(suite)?;
        let updated = index(&format!("{suite}-updates"))?;
        let mut debs = read_index(&released);
        debs.extend(read_index(&updated));
        for (name, pin) in packages.as_object_mut().into_iter().flatten() {
            let deb = debs.get(name.as_str()).ok_or_else(|| {
                DxError::failure(format!("{suite} {arch} has no {name} at {snapshot}"))
            })?;
            let (pool, file) = deb
                .file
                .strip_prefix("pool/")
                .and_then(|path| path.rsplit_once('/'))
                .ok_or_else(|| DxError::failure(format!("{} is not in the pool", deb.file)))?;
            let entry = pin
                .as_object_mut()
                .ok_or_else(|| DxError::failure(format!("{name} is not an object")))?;
            for (key, value) in [("deb", file), ("pool", pool), ("sha256", deb.sha256)] {
                let _previous = entry.insert(key.to_owned(), Value::String(value.to_owned()));
            }
        }
    }
    Ok(moved)
}

fn read_index(text: &str) -> BTreeMap<&str, Deb<'_>> {
    text.split("\n\n")
        .filter_map(|stanza| {
            let field = |name: &str| stanza.lines().find_map(|line| line.strip_prefix(name));
            Some((
                field("Package: ")?,
                Deb {
                    file: field("Filename: ")?,
                    sha256: field("SHA256: ")?,
                },
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discover::Findings;
    use crate::pins;
    use crate::pins::Rewritten;

    const PINS: &str = r#"{
  "packages": {
    "linux_arm64": {
      "libfoo1": {
        "copyright": "usr/share/doc/libfoo1/copyright",
        "deb": "libfoo1_1.0-1_arm64.deb",
        "libraries": {
          "libfoo.so.1": "usr/lib/aarch64-linux-gnu/libfoo.so.1"
        },
        "pool": "main/f/foo",
        "sha256": "arm-old"
      }
    },
    "linux_x86_64": {
      "libbar2": {
        "copyright": null,
        "deb": "libbar2_2.0_amd64.deb",
        "libraries": {},
        "pool": "main/b/bar",
        "sha256": "bar"
      },
      "libfoo1": {
        "copyright": "usr/share/doc/libfoo1/copyright",
        "deb": "libfoo1_1.0-1_amd64.deb",
        "libraries": {
          "libfoo.so.1": "usr/lib/x86_64-linux-gnu/libfoo.so.1"
        },
        "pool": "main/f/foo",
        "sha256": "amd-old"
      }
    }
  },
  "suite": "jammy",
  "version": "20260301T000000Z"
}
"#;

    const RELEASED_ARM64: &str =
        "Package: libfoo1\nFilename: pool/main/f/foo/libfoo1_1.0-1_arm64.deb\nSHA256: arm-old\n";

    const RELEASED_AMD64: &str = "\
Package: libbar2
Architecture: amd64
Filename: pool/main/b/bar/libbar2_2.0_amd64.deb
SHA256: bar

Package: libfoo1
Filename: pool/main/f/foo/libfoo1_1.0-1_amd64.deb
SHA256: amd-old
Description: foo
";

    const UPDATED_ARM64: &str =
        "Package: libfoo1\nFilename: pool/main/f/foo-1/libfoo1_1.0-2_arm64.deb\nSHA256: arm-new\n";

    const UPDATED_AMD64: &str =
        "Package: libfoo1\nFilename: pool/main/f/foo-1/libfoo1_1.0-2_amd64.deb\nSHA256: amd-new\n";

    fn archive(url: &str) -> Result<String, DxError> {
        let path = url
            .strip_prefix("https://snapshot.ubuntu.com/ubuntu/")
            .unwrap();
        let text = match path {
            "dists/jammy-updates/Release" => {
                "Origin: Ubuntu\nDate: Mon, 06 Apr 2026 09:05:07 UTC\nCodename: jammy\n"
            }
            "20260406T090507Z/dists/jammy/main/binary-arm64/Packages.gz" => RELEASED_ARM64,
            "20260406T090507Z/dists/jammy/main/binary-amd64/Packages.gz" => RELEASED_AMD64,
            "20260406T090507Z/dists/jammy-updates/main/binary-arm64/Packages.gz" => UPDATED_ARM64,
            "20260406T090507Z/dists/jammy-updates/main/binary-amd64/Packages.gz" => UPDATED_AMD64,
            other => return Err(DxError::failure(format!("unexpected {other}"))),
        };
        Ok(text.to_owned())
    }

    fn outdated(text: &str, fetch: &dyn Fetch) -> Findings {
        pins::outdated("core/jammy/pins.json", text, "", "", fetch)
    }

    fn rewrite(text: &str, snapshot: &str) -> Result<Option<Rewritten>, DxError> {
        pins::rewrite("core/jammy/pins.json", text, None, snapshot, &archive)
    }

    fn moved() -> String {
        PINS.replace("1.0-1_", "1.0-2_")
            .replace("main/f/foo", "main/f/foo-1")
            .replace("-old", "-new")
            .replace("20260301T000000Z", "20260406T090507Z")
    }

    #[test]
    fn an_updated_package_offers_the_newest_snapshot() {
        let found = outdated(PINS, &archive);
        assert_eq!(found.errors, []);
        assert_eq!(found.candidates.len(), 1);
        assert_eq!(found.candidates[0].package, "core/jammy/pins.json");
        assert_eq!(found.candidates[0].current, "20260301T000000Z");
        assert_eq!(found.candidates[0].latest, "20260406T090507Z");
        assert_eq!(found.candidates[0].published.as_deref(), Some("2026-04-06"));
    }

    #[test]
    fn a_later_snapshot_with_the_same_packages_is_no_update() {
        let current = moved().replace("20260406T090507Z", "20260402T000000Z");
        assert_eq!(outdated(&current, &archive), Findings::default());
    }

    #[test]
    fn a_failed_lookup_is_reported() {
        let found = outdated(PINS, &|_: &str| Err(DxError::failure("HTTP 503")));
        assert_eq!(found.candidates, []);
        assert_eq!(found.errors.len(), 1);
        assert_eq!(found.errors[0].reason, "HTTP 503");
    }

    #[test]
    fn a_rewrite_moves_the_files_and_the_snapshot_together() {
        let out = rewrite(PINS, "20260406T090507Z").unwrap().unwrap();
        assert_eq!(out.text, moved());
        assert_eq!(
            out.sources.to_string(),
            "publisher checksum: linux_arm64, linux_x86_64"
        );
        assert_eq!(rewrite(&moved(), "20260406T090507Z").unwrap(), None);
    }

    #[test]
    fn a_snapshot_that_has_not_happened_is_refused() {
        let error = rewrite(PINS, "20260406T090508Z").unwrap_err();
        assert!(error.to_string().contains("20260406T090507Z"), "{error}");
    }

    #[test]
    fn a_package_the_suite_dropped_is_named() {
        let gone = PINS.replace("libbar2\":", "libgone3\":");
        let error = rewrite(&gone, "20260406T090507Z").unwrap_err();
        assert!(error.to_string().contains("libgone3"), "{error}");
    }
}
