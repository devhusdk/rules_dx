use alloc::collections::BTreeSet;

use serde::Deserialize;
use serde_json::value::RawValue;

use crate::{Error, checked};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Pin {
    pub branch: Option<String>,
    pub identity: String,
    pub is_local: bool,
    pub location: String,
    pub revision: Option<String>,
    pub version: Option<String>,
}

impl Pin {
    #[inline]
    #[must_use]
    pub fn name(&self) -> String {
        if self.revision.is_some() {
            url_name(&self.location)
        } else {
            self.identity.clone()
        }
    }
}

type ReadPin = fn(&str, &str) -> Result<Pin, Error>;

#[inline]
pub fn pins(input: &str) -> Result<Vec<Pin>, Error> {
    let text = checked(input)?;
    let Header { version } = object(text, text)?;
    let version = version.get();
    let (raw_pins, read): (_, ReadPin) = match version {
        "1" => {
            let file: FirstFile<'_> = object(text, text)?;
            let inner: FirstObject<'_> = object(text, file.object.get())?;
            (inner.pins, read_first_pin)
        }
        "2" | "3" => {
            let file: LockFile<'_> = object(text, text)?;
            (file.pins, read_pin)
        }
        _ => {
            let problem =
                format!("unsupported lock version {version} (dx reads versions 1, 2 and 3)");
            return Err(Error::at(line_of(text, version), &problem));
        }
    };
    let mut seen = BTreeSet::new();
    let mut pins = Vec::new();
    for raw in raw_pins {
        let pin = read(text, raw.get())?;
        if !seen.insert(pin.identity.to_lowercase()) {
            let problem = format!("a second pin for {}", pin.identity);
            return Err(Error::at(line_of(text, raw.get()), &problem));
        }
        pins.push(pin);
    }
    Ok(pins)
}

fn read_first_pin(text: &str, raw: &str) -> Result<Pin, Error> {
    let FirstFields {
        package,
        location,
        state,
    } = object(text, raw)?;
    let State {
        branch,
        revision,
        version,
    } = object(text, state.get())?;
    let is_local = location.starts_with('/') || location.starts_with("file://");
    let identity = url_name(&location)
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_lowercase();
    if revision.is_none() || identity.trim().is_empty() || has_blank([&branch, &revision, &version])
    {
        return Err(Error::unreadable("pin", &package, line_of(text, raw)));
    }
    Ok(Pin {
        branch,
        identity,
        is_local,
        location,
        revision,
        version,
    })
}

fn has_blank(values: [&Option<String>; 3]) -> bool {
    values
        .into_iter()
        .flatten()
        .any(|value| value.trim().is_empty())
}

fn read_pin(text: &str, raw: &str) -> Result<Pin, Error> {
    let Fields {
        identity,
        kind,
        location,
        state,
        ..
    } = object(text, raw)?;
    let State {
        branch,
        revision,
        version,
    } = object(text, state.get())?;
    let is_read = match kind.as_str() {
        "localSourceControl" | "remoteSourceControl" => {
            revision.is_some() && !location.trim().is_empty()
        }
        "registry" => version.is_some(),
        _ => false,
    };
    if !is_read || identity.trim().is_empty() || has_blank([&branch, &revision, &version]) {
        return Err(Error::unreadable("pin", &identity, line_of(text, raw)));
    }
    Ok(Pin {
        branch,
        identity,
        is_local: kind == "localSourceControl",
        location,
        revision: revision.filter(|_| kind != "registry"),
        version,
    })
}

fn object<'text, T: Deserialize<'text>>(text: &str, part: &'text str) -> Result<T, Error> {
    let first = line_of(text, part);
    if !part.trim_start().starts_with('{') {
        return Err(Error::at(first, "expected an object"));
    }
    serde_json::from_str(part).map_err(|error| {
        let message = error.to_string();
        let problem = message.split(" at line ").next().unwrap_or(&message);
        Error::at(first + error.line() - 1, problem)
    })
}

fn line_of(text: &str, part: &str) -> usize {
    dx_error::line_at(text, part.as_ptr().addr() - text.as_ptr().addr())
}

#[inline]
#[must_use]
pub fn url_name(location: &str) -> String {
    let url = location.trim().trim_end_matches('/');
    let bare = url.strip_suffix(".git").unwrap_or(url);
    let plain = ["https://", "http://", "ssh://"]
        .iter()
        .find_map(|scheme| bare.strip_prefix(scheme))
        .unwrap_or(bare);
    let path = plain
        .strip_prefix("git@")
        .map_or_else(|| plain.to_owned(), |scp| scp.replacen(':', "/", 1));
    path.split_once('@')
        .map_or_else(|| path.clone(), |(_, rest)| rest.to_owned())
}

#[derive(Deserialize)]
struct Header<'text> {
    #[serde(borrow)]
    version: &'text RawValue,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FirstFile<'text> {
    #[serde(borrow)]
    object: &'text RawValue,
    #[serde(rename = "version")]
    _version: u8,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FirstObject<'text> {
    #[serde(borrow)]
    pins: Vec<&'text RawValue>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FirstFields<'text> {
    package: String,
    #[serde(rename = "repositoryURL")]
    location: String,
    #[serde(borrow)]
    state: &'text RawValue,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LockFile<'text> {
    #[serde(rename = "originHash")]
    _origin_hash: Option<String>,
    #[serde(borrow)]
    pins: Vec<&'text RawValue>,
    #[serde(rename = "version")]
    _version: u8,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields<'text> {
    identity: String,
    kind: String,
    location: String,
    #[serde(rename = "originalLocation")]
    _original_location: Option<String>,
    #[serde(borrow)]
    state: &'text RawValue,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    branch: Option<String>,
    revision: Option<String>,
    version: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs};

    const LOCK: &str = r#"{
  "originHash" : "0",
  "pins" : [
    {
      "identity" : "a",
      "kind" : "remoteSourceControl",
      "location" : "https://github.com/o/a.git",
      "state" : {
        "revision" : "r1",
        "version" : "1.0.0"
      }
    },
    {
      "identity" : "b",
      "kind" : "localSourceControl",
      "location" : "/src/b",
      "state" : {
        "branch" : "main",
        "revision" : "r2"
      }
    },
    {
      "identity" : "mona.c",
      "kind" : "registry",
      "location" : "",
      "state" : {
        "version" : "3.0.0"
      }
    }
  ],
  "version" : 3
}
"#;

    #[test]
    fn a_lock_lists_every_pin() {
        let pin = |identity: &str, location: &str, branch: &str, revision: &str, version: &str| {
            let filled = |value: &str| (!value.is_empty()).then(|| value.to_owned());
            Pin {
                branch: filled(branch),
                identity: identity.to_owned(),
                is_local: identity == "b",
                location: location.to_owned(),
                revision: filled(revision),
                version: filled(version),
            }
        };
        let want = [
            pin("a", "https://github.com/o/a.git", "", "r1", "1.0.0"),
            pin("b", "/src/b", "main", "r2", ""),
            pin("mona.c", "", "", "", "3.0.0"),
        ];
        for text in [
            LOCK.to_owned(),
            LOCK.replace('\n', "\r\n"),
            format!("\u{feff}{LOCK}"),
            LOCK.replace(
                "\"location\" : \"\",\n",
                "\"location\" : \"\",\n      \"originalLocation\" : \"https://github.com/mona/c.git\",\n",
            ),
            LOCK.replace("\"version\" : 3\n", "\"version\" : 2\n"),
        ] {
            let found = pins(&text).expect(&text);
            assert_eq!(found, want, "{text}");
            let names: Vec<_> = found.iter().map(Pin::name).collect();
            assert_eq!(names, ["github.com/o/a", "/src/b", "mona.c"]);
        }
        assert_eq!(pins("{\"pins\": [], \"version\": 2}"), Ok(Vec::new()));
    }

    #[test]
    fn a_lock_that_cannot_be_read_exactly_is_refused_with_its_line() {
        let a_state = "\"state\" : {\n        \"revision\" : \"r1\",\n        \"version\" : \"1.0.0\"\n      }";
        for (from, to, message, line) in [
            ("{\n", "[\n", "expected an object", 1),
            ("  ],\n", "  \n", "expected `,` or `]`", 31),
            ("  \"version\" : 3\n}", "", "EOF while parsing", 32),
            (
                "\"version\" : 3\n}",
                "\"version\" : 3\n}}",
                "trailing characters",
                32,
            ),
            (",\n  \"version\" : 3", "", "missing field `version`", 31),
            (
                "\"version\" : 3",
                "\"version\" : \"3\"",
                "unsupported lock version \"3\" (",
                31,
            ),
            (
                "\"version\" : 3",
                "\"version\" : 4",
                "unsupported lock version 4 (",
                31,
            ),
            (
                "\"version\" : 3",
                "\"version\" : 3,\n  \"version\" : 2",
                "duplicate field `version`",
                32,
            ),
            (
                "  \"pins\" :",
                "  \"object\" :",
                "unknown field `object`",
                3,
            ),
            (
                "\"pins\" : [",
                "\"pins\" : null, \"pins\" : [",
                "invalid type: null, expected a sequence",
                3,
            ),
            ("    {\n", "    1,\n    {\n", "expected an object", 4),
            (
                "      \"identity\" : \"b\",\n",
                "",
                "missing field `identity`",
                20,
            ),
            (
                "\"identity\" : \"b\"",
                "\"identity\" : 1",
                "invalid type: integer `1`, expected a string",
                14,
            ),
            (
                "\"identity\" : \"b\"",
                "\"identity\" : \"\"",
                "cannot read the pin \"\"",
                13,
            ),
            (
                "\"identity\" : \"b\"",
                "\"identity\" : \"A\"",
                "a second pin for A",
                13,
            ),
            (
                "      \"kind\" : \"registry\",\n",
                "",
                "missing field `kind`",
                28,
            ),
            (
                "\"kind\" : \"registry\"",
                "\"kind\" : \"fileSystem\"",
                "cannot read the pin \"mona.c\"",
                22,
            ),
            (
                "\"kind\" : \"registry\"",
                "\"kind\" : {\"registry\": null}",
                "invalid type: map, expected a string",
                24,
            ),
            (
                "      \"location\" : \"/src/b\",\n",
                "",
                "missing field `location`",
                20,
            ),
            (
                "\"location\" : \"/src/b\"",
                "\"location\" : null",
                "invalid type: null, expected a string",
                16,
            ),
            (
                "\"location\" : \"/src/b\"",
                "\"location\" : \" \"",
                "cannot read the pin \"b\"",
                13,
            ),
            (
                "a.git\",\n      \"state\" : {\n        \"revision\" : \"r1\",\n        \"version\" : \"1.0.0\"\n      }",
                "a.git\"",
                "missing field `state`",
                8,
            ),
            (
                "\"kind\" : \"registry\"",
                "\"kind\" : \"registry\", \"x\" : 1",
                "unknown field `x`",
                24,
            ),
            (
                "\"version\" : \"1.0.0\"",
                "\"tag\" : \"1.0.0\"",
                "unknown field `tag`",
                10,
            ),
            (a_state, "\"state\" : null", "expected an object", 8),
            (
                a_state,
                "\"state\" : [null, \"r1\", null]",
                "expected an object",
                8,
            ),
            (
                "        \"revision\" : \"r1\",\n",
                "",
                "cannot read the pin \"a\"",
                4,
            ),
            (
                "\"revision\" : \"r1\"",
                "\"revision\" : [1]",
                "invalid type: sequence, expected a string",
                9,
            ),
            (
                "\"version\" : \"1.0.0\"",
                "\"version\" : 1",
                "invalid type: integer `1`, expected a string",
                10,
            ),
            (
                "\"version\" : \"1.0.0\"",
                "\"version\" : \"\"",
                "cannot read the pin \"a\"",
                4,
            ),
            (
                "\"branch\" : \"main\"",
                "\"branch\" : true",
                "invalid type: boolean `true`, expected a string",
                18,
            ),
            (
                "        \"version\" : \"3.0.0\"\n",
                "",
                "cannot read the pin \"mona.c\"",
                22,
            ),
        ] {
            assert!(LOCK.contains(from), "{from}");
            let broken = LOCK.replacen(from, to, 1);
            for text in [broken.replace('\n', "\r\n"), broken] {
                let error = pins(&text).expect_err(&text);
                assert!(error.to_string().starts_with(message), "{text}{error}");
                assert_eq!(error.line(), Some(line), "{text}{error}");
            }
        }
        for (text, message) in [
            ("[[], 3]", "expected an object"),
            ("{\"version\": 3}", "missing field `pins`"),
        ] {
            let error = pins(text).expect_err(text);
            assert!(error.to_string().starts_with(message), "{error}");
        }
        let conflict = pins(&format!("{{\n<<<<<<< HEAD\n{LOCK}")).expect_err("conflict");
        assert!(
            conflict
                .to_string()
                .starts_with("merge conflict marker on line 2"),
            "{conflict}"
        );
    }

    #[test]
    fn a_lock_of_version_1_names_each_pin_after_its_url() {
        let text = r#"{
  "object": {
    "pins": [
      {
        "package": "Numerics",
        "repositoryURL": "https://github.com/apple/Swift-Numerics.git",
        "state": { "branch": null, "revision": "r1", "version": "1.0.0" }
      },
      {
        "package": "Local",
        "repositoryURL": "/src/local",
        "state": { "branch": "main", "revision": "r2", "version": null }
      }
    ]
  },
  "version": 1
}
"#;
        let found = pins(text).expect("pins");
        let seen: Vec<_> = found
            .iter()
            .map(|pin| (pin.identity.as_str(), pin.name(), pin.is_local))
            .collect();
        assert_eq!(
            seen,
            [
                (
                    "swift-numerics",
                    "github.com/apple/Swift-Numerics".to_owned(),
                    false
                ),
                ("local", "/src/local".to_owned(), true),
            ]
        );
        let error = pins(&text.replace("\"r1\"", "null")).expect_err("no revision");
        assert!(
            error
                .to_string()
                .starts_with("cannot read the pin \"Numerics\""),
            "{error}"
        );
    }

    #[test]
    fn a_location_is_named_without_scheme_user_and_suffix() {
        for location in [
            "git@github.com:o/r.git",
            "http://github.com/o/r",
            "https://github.com/o/r.git/",
            "https://u@github.com/o/r/",
            "ssh://git@github.com/o/r.git",
        ] {
            assert_eq!(url_name(location), "github.com/o/r", "{location}");
        }
    }

    #[test]
    fn a_lock_that_swift_wrote_is_read() {
        let path = env::var_os("PACKAGE_RESOLVED").expect("PACKAGE_RESOLVED");
        let found = pins(&fs::read_to_string(path).expect("lock")).expect("pins");
        let names: Vec<_> = found.iter().map(Pin::name).collect();
        assert_eq!(names, ["github.com/apple/swift-argument-parser"]);
    }
}
