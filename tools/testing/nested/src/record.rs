use std::collections::{BTreeMap, BTreeSet};

use crate::cache;

const CONTEXT: u64 = 2;
const DOWNLOAD: u64 = 4;
const DOWNLOAD_AND_EXTRACT: u64 = 5;
const REPOSITORY: &str = "repository @@";

struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    fn varint(&mut self) -> Option<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let (&byte, rest) = self.bytes.split_first()?;
            self.bytes = rest;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }

    fn take(&mut self, len: u64) -> Option<&'a [u8]> {
        let len = usize::try_from(len).ok()?;
        if len > self.bytes.len() {
            return None;
        }
        let (head, rest) = self.bytes.split_at(len);
        self.bytes = rest;
        Some(head)
    }

    fn field(&mut self) -> Option<(u64, &'a [u8])> {
        let tag = self.varint()?;
        let payload: &[u8] = match tag & 7 {
            0 => {
                self.varint()?;
                &[]
            }
            1 => self.take(8)?,
            2 => {
                let len = self.varint()?;
                self.take(len)?
            }
            5 => self.take(4)?,
            _ => return None,
        };
        let payload = if tag & 7 == 2 { payload } else { &[] };
        Some((tag >> 3, payload))
    }
}

struct Download {
    url: Option<String>,
    digest: Option<String>,
}

fn parse_download(message: &[u8], integrity: u64) -> Option<Download> {
    let mut reader = Reader { bytes: message };
    let mut url = None;
    let mut sha256 = String::new();
    let mut sri = String::new();
    while !reader.bytes.is_empty() {
        let (number, payload) = reader.field()?;
        let text = || String::from_utf8_lossy(payload).into_owned();
        match number {
            1 if url.is_none() => url = Some(text()),
            3 => sha256 = text(),
            n if n == integrity => sri = text(),
            _ => {}
        }
    }
    let digest = if sha256.is_empty() {
        cache::integrity_hex(&sri)
    } else {
        Some(sha256)
    };
    Some(Download { url, digest })
}

fn download(message: &[u8], integrity: u64) -> Option<(String, String)> {
    let Download { url, digest } = parse_download(message, integrity)?;
    Some((url?, digest?))
}

#[must_use]
pub fn downloads(log: &[u8]) -> Vec<(String, String)> {
    let mut found = BTreeSet::new();
    let mut reader = Reader { bytes: log };
    while !reader.bytes.is_empty() {
        let Some(len) = reader.varint() else { break };
        let Some(event) = reader.take(len) else { break };
        let mut fields = Reader { bytes: event };
        while !fields.bytes.is_empty() {
            let Some((number, payload)) = fields.field() else {
                break;
            };
            let entry = match number {
                DOWNLOAD => download(payload, 5),
                DOWNLOAD_AND_EXTRACT => download(payload, 6),
                _ => None,
            };
            found.extend(entry);
        }
    }
    found.into_iter().collect()
}

#[must_use]
pub fn contexts(log: &[u8]) -> Vec<String> {
    let mut found = BTreeSet::new();
    let mut reader = Reader { bytes: log };
    while !reader.bytes.is_empty() {
        let Some(len) = reader.varint() else { break };
        let Some(event) = reader.take(len) else { break };
        let mut fields = Reader { bytes: event };
        while !fields.bytes.is_empty() {
            let Some((number, payload)) = fields.field() else {
                break;
            };
            if number == CONTEXT {
                found.insert(String::from_utf8_lossy(payload).into_owned());
            }
        }
    }
    found.into_iter().collect()
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Fetches {
    pub ran: BTreeSet<String>,
    pub downloaded: BTreeSet<String>,
    pub archives: BTreeMap<String, String>,
    pub unchecked: BTreeSet<String>,
    pub unreadable: BTreeSet<String>,
}

impl Fetches {
    pub fn add(&mut self, log: &[u8]) {
        let mut reader = Reader { bytes: log };
        while !reader.bytes.is_empty() {
            let Some(len) = reader.varint() else { break };
            let Some(event) = reader.take(len) else { break };
            let mut fields = Reader { bytes: event };
            let mut context = String::new();
            let mut downloads = Vec::new();
            while !fields.bytes.is_empty() {
                let Some((number, payload)) = fields.field() else {
                    break;
                };
                match number {
                    CONTEXT => context = String::from_utf8_lossy(payload).into_owned(),
                    DOWNLOAD => downloads.push(parse_download(payload, 5)),
                    DOWNLOAD_AND_EXTRACT => downloads.push(parse_download(payload, 6)),
                    _ => {}
                }
            }
            let repo = context.strip_prefix(REPOSITORY).map(str::to_owned);
            let owner = repo.clone().unwrap_or(context);
            for download in &downloads {
                let Some(download) = download else {
                    self.unreadable.insert(owner.clone());
                    continue;
                };
                match (&download.digest, &download.url) {
                    (Some(digest), _) => {
                        self.archives
                            .entry(digest.clone())
                            .or_insert_with(|| owner.clone());
                    }
                    (None, url) => {
                        self.unchecked
                            .insert(url.clone().unwrap_or_else(|| owner.clone()));
                    }
                }
            }
            let downloads = !downloads.is_empty();
            if let Some(repo) = repo {
                if downloads {
                    self.downloaded.insert(repo.clone());
                }
                self.ran.insert(repo);
            }
        }
    }

    #[must_use]
    pub fn download_free(&self, repo: &str) -> bool {
        self.ran.contains(repo) && !self.downloaded.contains(repo)
    }
}

const RUST_DIST: &str = "https://static.rust-lang.org/dist/";

/// Rust components that a command fetches only when it runs: Clippy under lint and llvm-tools
/// under `bazel coverage`. The analysis passes of the other hosts therefore never fetch them.
const RUST_RUN_COMPONENTS: [&str; 2] = ["clippy", "llvm-tools"];

/// The `rules_rust` file mapping each `dist/` path to its sha256, the same on every host.
pub const RUST_KNOWN_SHAS: &str = "external/rules_rust+/rust/private/known_shas.bzl";

/// The run-only Rust components for every host whose `rustc` is in `entries`, when the recording
/// host ran that component. `known_shas` is the text of [`RUST_KNOWN_SHAS`].
///
/// # Errors
///
/// Returns `Err` naming a component that `known_shas` has no checksum for.
pub fn rust_run_components(
    entries: &BTreeMap<String, String>,
    known_shas: &str,
) -> Result<Vec<(String, String)>, String> {
    let dist: Vec<(&str, &str)> = entries
        .keys()
        .filter_map(|url| url.strip_prefix(RUST_DIST))
        .filter_map(|path| path.rsplit_once('/').map_or(Some(("", path)), Some))
        .collect();
    let mut added = Vec::new();
    for component in RUST_RUN_COMPONENTS {
        let prefix = format!("{component}-");
        let ran = dist.iter().any(|(_, file)| {
            file.strip_prefix(&prefix)
                .is_some_and(|rest| !rest.is_empty())
        });
        if !ran {
            continue;
        }
        for (dir, file) in &dist {
            let Some(rest) = file.strip_prefix("rustc-") else {
                continue;
            };
            let key = if dir.is_empty() {
                format!("{component}-{rest}")
            } else {
                format!("{dir}/{component}-{rest}")
            };
            let url = format!("{RUST_DIST}{key}");
            if entries.contains_key(&url) {
                continue;
            }
            let sha256 = known_shas
                .lines()
                .find_map(|line| {
                    let (name, sha256) = line.trim().split_once(':')?;
                    (name.trim().trim_matches('"') == key).then(|| {
                        sha256
                            .trim()
                            .trim_end_matches(',')
                            .trim_matches('"')
                            .to_owned()
                    })
                })
                .ok_or_else(|| format!("{RUST_KNOWN_SHAS} has no checksum for {key}"))?;
            added.push((url, sha256));
        }
    }
    Ok(added)
}

/// A tool that a repository rule downloads for the host it runs on, from a table in a `.bzl` file
/// of its module that maps a host key to the URL and sha256. The keys are those the rule picks
/// on each supported host, so a record of one host lists the tool for all of them.
pub struct HostTool {
    /// The table file, relative to an output base.
    pub table: &'static str,
    pub keys: [&'static str; 6],
}

pub const HOST_TOOLS: [HostTool; 2] = [
    HostTool {
        table: "external/rules_rust+/crate_universe/private/urls.bzl",
        keys: [
            "x86_64-unknown-linux-musl",
            "aarch64-unknown-linux-musl",
            "x86_64-apple-darwin",
            "aarch64-apple-darwin",
            "x86_64-pc-windows-msvc",
            "aarch64-pc-windows-msvc",
        ],
    },
    HostTool {
        table: "external/tar.bzl+/tar/toolchain/versions.bzl",
        keys: [
            "linux_amd64",
            "linux_arm64",
            "darwin_amd64",
            "darwin_arm64",
            "windows_amd64",
            "windows_arm64",
        ],
    },
];

/// The URL and sha256 of each key of a `.bzl` table, from `"key": "url"` and `"key": "sha256"`
/// entries in one or two dicts, or `"key": ("url", "sha256")`. Comment lines are skipped.
fn table_entries(text: &str) -> BTreeMap<String, (Option<String>, Option<String>)> {
    let mut entries: BTreeMap<String, (Option<String>, Option<String>)> = BTreeMap::new();
    let mut key: Option<String> = None;
    for line in text
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
    {
        let mut rest = line;
        while let Some((_, after)) = rest.split_once('"') {
            let Some((quoted, tail)) = after.split_once('"') else {
                break;
            };
            rest = tail;
            if tail.trim_start().starts_with(':') {
                key = Some(quoted.to_owned());
                continue;
            }
            let Some(key) = key.as_ref() else {
                continue;
            };
            let entry = entries.entry(key.clone()).or_default();
            if quoted.starts_with("https://") {
                entry.0 = Some(quoted.to_owned());
            } else if quoted.len() == 64 && quoted.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                entry.1 = Some(quoted.to_owned());
            }
        }
    }
    entries
}

/// The [`HOST_TOOLS`] of every supported host for each tool `entries` lists for one host.
/// `table` returns the text of a table file, empty when no output base holds it.
///
/// # Errors
///
/// Returns `Err` naming a key the table of a recorded tool lacks.
pub fn host_tools(
    entries: &BTreeMap<String, String>,
    table: &dyn Fn(&str) -> String,
) -> Result<Vec<(String, String)>, String> {
    let mut added = Vec::new();
    for tool in &HOST_TOOLS {
        let text = table(tool.table);
        let known = table_entries(&text);
        let recorded = tool.keys.iter().any(|key| {
            known
                .get(*key)
                .and_then(|(url, _)| url.as_ref())
                .is_some_and(|url| entries.contains_key(url))
        });
        if !recorded {
            continue;
        }
        for key in tool.keys {
            match known.get(key) {
                Some((Some(url), Some(sha256))) => {
                    if !entries.contains_key(url) {
                        added.push((url.clone(), sha256.clone()));
                    }
                }
                _ => return Err(format!("{} has no URL and sha256 for {key}", tool.table)),
            }
        }
    }
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(number: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = vec![
            (number << 3) | 2,
            u8::try_from(payload.len()).expect("short"),
        ];
        out.extend_from_slice(payload);
        out
    }

    fn event(number: u8, message: &[u8]) -> Vec<u8> {
        let mut inner = field(1, b"location");
        inner.extend(field(number, message));
        let mut out = vec![u8::try_from(inner.len()).expect("short")];
        out.extend(inner);
        out
    }

    fn sha() -> String {
        "4e50948f".repeat(8)
    }

    #[test]
    fn reads_the_sorted_unique_contexts() {
        let with = |context: &[u8]| {
            let mut inner = field(1, b"location");
            inner.extend(field(2, context));
            let mut out = vec![u8::try_from(inner.len()).expect("short")];
            out.extend(inner);
            out
        };
        let mut log = with(b"@@x//:r");
        log.extend(with(b"@@a//:r"));
        log.extend(with(b"@@x//:r"));
        assert_eq!(contexts(&log), ["@@a//:r", "@@x//:r"]);
        assert_eq!(contexts(&[]), [] as [String; 0]);
    }

    #[test]
    fn reads_download_and_download_and_extract() {
        let mut first = field(1, b"https://a/x");
        first.extend(field(1, b"https://mirror/x"));
        first.extend(field(3, sha().as_bytes()));
        let mut second = field(1, b"https://b/y");
        second.extend(field(3, sha().as_bytes()));
        let mut log = event(4, &first);
        log.extend(event(5, &second));
        assert_eq!(
            downloads(&log),
            vec![
                ("https://a/x".to_owned(), sha()),
                ("https://b/y".to_owned(), sha()),
            ]
        );
    }

    #[test]
    fn falls_back_to_the_integrity_and_skips_unchecked_downloads() {
        let mut with_integrity = field(1, b"https://a/x");
        with_integrity.extend(field(
            5,
            ["sha256-Tk6Uj7uFZLijo7PzGzz", "+z9y+0mP2eoEw+32y+KHwEGM="]
                .concat()
                .as_bytes(),
        ));
        let unchecked = field(1, b"https://c/z");
        let mut log = event(4, &with_integrity);
        log.extend(event(4, &unchecked));
        let found = downloads(&log);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, "https://a/x");
        assert_eq!(found[0].1.len(), 64);
    }

    #[test]
    fn tells_download_free_repositories_from_downloading_and_cached_ones() {
        let with = |context: &[u8], number: u8| {
            let mut inner = field(1, b"location");
            inner.extend(field(2, context));
            inner.extend(field(number, &field(1, b"file:///x")));
            let mut out = vec![u8::try_from(inner.len()).expect("short")];
            out.extend(inner);
            out
        };
        let mut log = with(b"repository @@+ext+hub", 8);
        log.extend(with(b"repository @@+ext+dl", 4));
        log.extend(with(b"repository @@+ext+dl", 8));
        log.extend(with(b"repository @@rules_x+", 5));
        log.extend(with(b"@@other//:r", 4));
        let mut fetches = Fetches::default();
        fetches.add(&log);
        assert_eq!(
            fetches.ran.iter().collect::<Vec<_>>(),
            ["+ext+dl", "+ext+hub", "rules_x+"]
        );
        assert_eq!(
            fetches.downloaded.iter().collect::<Vec<_>>(),
            ["+ext+dl", "rules_x+"]
        );
        assert!(fetches.download_free("+ext+hub"));
        assert!(!fetches.download_free("+ext+dl"));
        assert!(!fetches.download_free("cached+"));
    }

    #[test]
    fn keeps_each_archive_digest_with_its_first_fetcher_and_the_unchecked_urls() {
        let with = |context: &[u8], number: u8, message: &[u8]| {
            let mut inner = field(1, b"location");
            inner.extend(field(2, context));
            inner.extend(field(number, message));
            let mut out = vec![u8::try_from(inner.len()).expect("short")];
            out.extend(inner);
            out
        };
        let mut checked = field(1, b"https://a/x");
        checked.extend(field(3, sha().as_bytes()));
        let mut log = with(b"repository @@rules_x+", 5, &checked);
        log.extend(with(b"repository @@rules_y+", 4, &checked));
        log.extend(with(b"module extension ext", 4, &field(1, b"https://c/z")));
        log.extend(with(b"repository @@rules_z+", 4, &[9, 1]));
        let mut fetches = Fetches::default();
        fetches.add(&log);
        assert_eq!(
            fetches.archives.into_iter().collect::<Vec<_>>(),
            [(sha(), "rules_x+".to_owned())]
        );
        assert_eq!(
            fetches.unchecked.into_iter().collect::<Vec<_>>(),
            ["https://c/z"]
        );
        assert_eq!(
            fetches.unreadable.into_iter().collect::<Vec<_>>(),
            ["rules_z+"]
        );
        assert_eq!(
            fetches.downloaded.into_iter().collect::<Vec<_>>(),
            ["rules_x+", "rules_y+", "rules_z+"]
        );
    }

    #[test]
    fn a_truncated_log_keeps_what_was_read() {
        let mut message = field(1, b"https://a/x");
        message.extend(field(3, sha().as_bytes()));
        let mut log = event(4, &message);
        log.extend([9, 1]);
        assert_eq!(downloads(&log).len(), 1);
    }

    #[test]
    fn rust_run_components_follow_the_rustc_of_every_host() {
        let dist = |file: &str| format!("{RUST_DIST}{file}");
        let entries: BTreeMap<String, String> = [
            (dist("rustc-1.9.0-a-linux.tar.xz"), "r1".to_owned()),
            (dist("rustc-1.9.0-b-darwin.tar.xz"), "r2".to_owned()),
            (dist("clippy-1.9.0-a-linux.tar.xz"), "c1".to_owned()),
            (
                dist("2024-02-08/rustc-nightly-c-win.tar.xz"),
                "r3".to_owned(),
            ),
        ]
        .into_iter()
        .collect();
        let known = concat!(
            "FILE_KEY_TO_SHA = {\n",
            "    \"clippy-1.9.0-b-darwin.tar.xz\": \"c2\",\n",
            "    \"2024-02-08/clippy-nightly-c-win.tar.xz\": \"c3\",\n",
            "}\n",
        );
        assert_eq!(
            rust_run_components(&entries, known).expect("known"),
            [
                (
                    dist("2024-02-08/clippy-nightly-c-win.tar.xz"),
                    "c3".to_owned()
                ),
                (dist("clippy-1.9.0-b-darwin.tar.xz"), "c2".to_owned()),
            ]
        );
        let error = rust_run_components(&entries, "").expect_err("unknown");
        assert!(
            error.contains("no checksum for 2024-02-08/clippy-nightly-c-win"),
            "{error}"
        );
        let without_clippy: BTreeMap<String, String> = entries
            .into_iter()
            .filter(|(url, _)| !url.contains("clippy"))
            .collect();
        assert_eq!(rust_run_components(&without_clippy, "").expect("none"), []);
    }

    #[test]
    fn host_tools_list_the_tool_of_every_host_from_its_table() {
        let tool = &HOST_TOOLS[0];
        let url = |key: &str| format!("https://example.com/cargo-bazel-{key}");
        let sha = |index: usize| format!("{index:064x}");
        let mut text =
            String::from("# \"x86_64-apple-darwin\": \"https://example.com/comment\",\nURLS = {\n");
        for key in tool.keys {
            text.push_str(&format!("  \"{key}\": \"{}\",\n", url(key)));
        }
        text.push_str("}\nSHA256S = {\n");
        for (index, key) in tool.keys.iter().enumerate() {
            text.push_str(&format!("  \"{key}\": \"{}\",\n", sha(index)));
        }
        text.push_str("}\n");
        let table = |path: &str| {
            if path == tool.table {
                text.clone()
            } else {
                String::new()
            }
        };
        let entries: BTreeMap<String, String> = [(url(tool.keys[0]), sha(0))].into_iter().collect();
        let added = host_tools(&entries, &table).expect("tools");
        let expected: Vec<(String, String)> = tool
            .keys
            .iter()
            .enumerate()
            .skip(1)
            .map(|(index, key)| (url(key), sha(index)))
            .collect();
        assert_eq!(added, expected);
        assert_eq!(host_tools(&BTreeMap::new(), &table).expect("none"), []);
    }

    #[test]
    fn table_entries_read_tuples() {
        let text = "T = {\n    \"linux_amd64\": (\n        \"https://e/tar\",\n        \""
            .to_owned()
            + &"a".repeat(64)
            + "\",\n    ),\n}\n";
        assert_eq!(
            table_entries(&text).get("linux_amd64"),
            Some(&(Some("https://e/tar".to_owned()), Some("a".repeat(64))))
        );
    }
}
