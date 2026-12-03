use std::fmt::Write as _;
use std::path::Path;

const UNIT_DEPTH: usize = 3;
const REFRESH: &str = "tools/dx check --apply --affected";

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum LockError {
    #[error("{side} is not a JSON object")]
    NotObject { side: &'static str },
    #[error("both sides changed {path}")]
    Collision { path: String },
    #[error("the merge is not valid JSON: {0}")]
    Invalid(String),
}

fn skip_space(text: &str, from: usize) -> usize {
    text.get(from..)
        .map_or(text.len(), |rest| text.len() - rest.trim_start().len())
}

fn string_end(bytes: &[u8], open: usize) -> Option<usize> {
    let mut at = open + 1;
    while let Some(byte) = bytes.get(at) {
        match byte {
            b'\\' => at += 2,
            b'"' => return Some(at + 1),
            _ => at += 1,
        }
    }
    None
}

fn value_end(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    match bytes.get(start)? {
        b'"' => string_end(bytes, start),
        b'{' | b'[' => {
            let mut depth = 0usize;
            let mut at = start;
            while let Some(byte) = bytes.get(at) {
                match byte {
                    b'"' => {
                        at = string_end(bytes, at)?;
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth = depth.checked_sub(1)?;
                        if depth == 0 {
                            return Some(at + 1);
                        }
                    }
                    _ => {}
                }
                at += 1;
            }
            None
        }
        _ => {
            let rest = text.get(start..)?;
            Some(
                start
                    + rest
                        .find([',', '}', ']', ' ', '\n', '\r', '\t'])
                        .unwrap_or(rest.len()),
            )
        }
    }
}

type Members<'a> = Vec<(&'a str, &'a str)>;

fn members(text: &str) -> Option<Members<'_>> {
    let text = text.trim();
    if !text.starts_with('{') {
        return None;
    }
    let mut found = Vec::new();
    let mut at = skip_space(text, 1);
    while text.as_bytes().get(at) == Some(&b'"') {
        let key_end = string_end(text.as_bytes(), at)?;
        let key = text.get(at..key_end)?;
        let colon = skip_space(text, key_end);
        if text.as_bytes().get(colon) != Some(&b':') {
            return None;
        }
        let start = skip_space(text, colon + 1);
        let end = value_end(text, start)?;
        found.push((key, text.get(start..end)?));
        at = skip_space(text, end);
        if text.as_bytes().get(at) == Some(&b',') {
            at = skip_space(text, at + 1);
        }
    }
    (text.as_bytes().get(at) == Some(&b'}')).then_some(found)
}

fn find<'a>(all: &Members<'a>, key: &str) -> Option<&'a str> {
    all.iter().find(|(name, _)| *name == key).map(|(_, v)| *v)
}

fn key_order<'a>(ours: &Members<'a>, theirs: &Members<'a>) -> Vec<&'a str> {
    let mut order: Vec<&str> = ours.iter().map(|(key, _)| *key).collect();
    let mut after: Option<&str> = None;
    for (key, _) in theirs {
        if !order.contains(key) {
            let at = after
                .and_then(|prev| order.iter().position(|seen| *seen == prev))
                .map_or(0, |at| at + 1);
            order.insert(at, key);
        }
        after = Some(key);
    }
    order
}

fn plain(key: &str) -> &str {
    key.trim_matches('"')
}

fn merge_value(
    (base, ours, theirs): (Option<&str>, Option<&str>, Option<&str>),
    depth: usize,
    path: &mut Vec<String>,
) -> Result<Option<String>, LockError> {
    let same = |a: Option<&str>, b: Option<&str>| a.map(str::trim) == b.map(str::trim);
    if same(ours, theirs) || same(theirs, base) {
        return Ok(ours.map(|text| text.trim().to_owned()));
    }
    if same(ours, base) {
        return Ok(theirs.map(|text| text.trim().to_owned()));
    }
    let objects = match (ours.and_then(members), theirs.and_then(members)) {
        (Some(ours), Some(theirs)) if depth < UNIT_DEPTH => Some((ours, theirs)),
        _ => None,
    };
    let base_members = match base {
        None => Some(Vec::new()),
        Some(text) => members(text),
    };
    let (Some((ours, theirs)), Some(base)) = (objects, base_members) else {
        return Err(LockError::Collision {
            path: path.join(" "),
        });
    };
    let mut merged = Vec::new();
    for key in key_order(&ours, &theirs) {
        path.push(plain(key).to_owned());
        let value = merge_value(
            (find(&base, key), find(&ours, key), find(&theirs, key)),
            depth + 1,
            path,
        )?;
        path.pop();
        if let Some(value) = value {
            merged.push((key, value));
        }
    }
    if depth > 0 {
        merged.sort_by_cached_key(|(key, _)| sort_key(key));
    }
    Ok(Some(render(&merged, depth)))
}

fn sort_key(key: &str) -> Vec<u16> {
    let decoded = serde_json::from_str::<String>(key).unwrap_or_else(|_| plain(key).to_owned());
    decoded.encode_utf16().collect()
}

fn render(members: &[(&str, String)], depth: usize) -> String {
    if members.is_empty() {
        return "{}".to_owned();
    }
    let inner = "  ".repeat(depth + 1);
    let mut out = String::from("{\n");
    for (at, (key, value)) in members.iter().enumerate() {
        let comma = if at + 1 == members.len() { "" } else { "," };
        let _ = writeln!(out, "{inner}{key}: {value}{comma}");
    }
    out.push_str(&"  ".repeat(depth));
    out.push('}');
    out
}

pub fn merge_lock(base: &str, ours: &str, theirs: &str) -> Result<String, LockError> {
    let base = if base.trim().is_empty() { "{}" } else { base };
    for (side, text) in [("base", base), ("ours", ours), ("theirs", theirs)] {
        if members(text).is_none() {
            return Err(LockError::NotObject { side });
        }
    }
    let merged = merge_value((Some(base), Some(ours), Some(theirs)), 0, &mut Vec::new())?
        .unwrap_or_else(|| "{}".to_owned());
    serde_json::from_str::<serde_json::Value>(&merged)
        .map_err(|error| LockError::Invalid(error.to_string()))?;
    Ok(if ours.ends_with('\n') {
        format!("{merged}\n")
    } else {
        merged
    })
}

fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|error| format!("cannot read {path}: {error}"))
}

fn merge_files(args: &[String]) -> Result<(), String> {
    let [base, ours, theirs, ..] = args else {
        return Err("usage: lock_merge <base> <ours> <theirs> [<path>]".to_owned());
    };
    let name = args
        .get(3)
        .and_then(|path| Path::new(path).file_name())
        .and_then(|name| name.to_str())
        .unwrap_or("MODULE.bazel.lock");
    let merged = merge_lock(&read(base)?, &read(ours)?, &read(theirs)?).map_err(|error| {
        format!("{name}: {error}; run `{REFRESH}` to regenerate it, then `git add {name}`")
    })?;
    std::fs::write(ours, merged).map_err(|error| format!("cannot write {ours}: {error}"))
}

#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    match merge_files(args) {
        Ok(()) => 0,
        Err(message) => {
            dx_error::stdio::eprint_line(format_args!("lock_merge: {message}"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lock(hashes: &[(&str, &str)], extensions: &[(&str, &[(&str, &str)])]) -> String {
        let entries = |pairs: Vec<String>| {
            if pairs.is_empty() {
                "{}".to_owned()
            } else {
                format!("{{\n{}\n  }}", pairs.join(",\n"))
            }
        };
        let hashes = entries(
            hashes
                .iter()
                .map(|(url, hash)| format!("    \"{url}\": \"{hash}\""))
                .collect(),
        );
        let extensions = entries(
            extensions
                .iter()
                .map(|(name, factors)| {
                    let inner: Vec<String> = factors
                        .iter()
                        .map(|(factor, digest)| {
                            format!("        \"{factor}\": {{\n          \"digest\": \"{digest}\"\n        }}")
                        })
                        .collect();
                    format!("    \"{name}\": {{\n{}\n    }}", inner.join(",\n"))
                })
                .collect(),
        );
        format!(
            "{{\n  \"lockFileVersion\": 26,\n  \"registryFileHashes\": {hashes},\n  \"moduleExtensions\": {extensions}\n}}\n"
        )
    }

    const BASE_HASHES: [(&str, &str); 2] = [("a/MODULE.bazel", "h1"), ("c/MODULE.bazel", "h3")];
    const BASE_EXT: [(&str, &[(&str, &str)]); 2] = [
        ("@@x//:e.bzl%x", &[("general", "d1")]),
        ("@@y//:e.bzl%y", &[("general", "d2")]),
    ];

    fn base() -> String {
        lock(&BASE_HASHES, &BASE_EXT)
    }

    #[test]
    fn edits_of_different_entries_merge() {
        let ours = lock(
            &[
                ("a/MODULE.bazel", "h1"),
                ("b/MODULE.bazel", "h2"),
                ("c/MODULE.bazel", "h3"),
            ],
            &BASE_EXT,
        );
        let theirs = lock(
            &BASE_HASHES,
            &[
                ("@@x//:e.bzl%x", &[("general", "d1"), ("os:linux", "d9")]),
                ("@@y//:e.bzl%y", &[("general", "d3")]),
            ],
        );
        let want = lock(
            &[
                ("a/MODULE.bazel", "h1"),
                ("b/MODULE.bazel", "h2"),
                ("c/MODULE.bazel", "h3"),
            ],
            &[
                ("@@x//:e.bzl%x", &[("general", "d1"), ("os:linux", "d9")]),
                ("@@y//:e.bzl%y", &[("general", "d3")]),
            ],
        );
        assert_eq!(merge_lock(&base(), &ours, &theirs), Ok(want.clone()));
        assert_eq!(merge_lock(&base(), &theirs, &ours), Ok(want));
    }

    #[test]
    fn keys_both_sides_add_come_out_sorted() {
        let cases: [(&[&str], &[&str]); 3] = [
            (&["z"], &["y"]),
            (&["b", "d"], &["bb", "e"]),
            (&["z"], &["0"]),
        ];
        let hashes = |letters: &[&str]| {
            let mut names: Vec<String> = BASE_HASHES
                .iter()
                .map(|(name, _)| (*name).to_owned())
                .chain(
                    letters
                        .iter()
                        .map(|letter| format!("{letter}/MODULE.bazel")),
                )
                .collect();
            names.sort();
            names.dedup();
            let pairs: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "h")).collect();
            lock(&pairs, &BASE_EXT)
        };
        for (ours_adds, theirs_adds) in cases {
            let merged = merge_lock(&base(), &hashes(ours_adds), &hashes(theirs_adds)).unwrap();
            let both: Vec<&str> = ours_adds.iter().chain(theirs_adds).copied().collect();
            assert_eq!(merged, hashes(&both), "{ours_adds:?} {theirs_adds:?}");
        }
    }

    #[test]
    fn the_same_entry_changed_on_both_sides_collides() {
        let ours = lock(
            &BASE_HASHES,
            &[BASE_EXT[0], ("@@y//:e.bzl%y", &[("general", "d3")])],
        );
        let theirs = lock(
            &BASE_HASHES,
            &[BASE_EXT[0], ("@@y//:e.bzl%y", &[("general", "d4")])],
        );
        assert_eq!(
            merge_lock(&base(), &ours, &theirs),
            Err(LockError::Collision {
                path: "moduleExtensions @@y//:e.bzl%y general".to_owned()
            })
        );
        let same = merge_lock(&base(), &ours, &ours);
        assert_eq!(same, Ok(ours));
    }

    #[test]
    fn a_delete_beside_an_untouched_entry_wins_and_beside_an_edit_collides() {
        let deleted = lock(&[BASE_HASHES[0]], &BASE_EXT);
        let edited = lock(
            &BASE_HASHES,
            &[BASE_EXT[0], ("@@y//:e.bzl%y", &[("general", "d3")])],
        );
        let merged = lock(
            &[BASE_HASHES[0]],
            &[BASE_EXT[0], ("@@y//:e.bzl%y", &[("general", "d3")])],
        );
        assert_eq!(merge_lock(&base(), &deleted, &edited), Ok(merged));
        let changed = lock(&[BASE_HASHES[0], ("c/MODULE.bazel", "h4")], &BASE_EXT);
        assert_eq!(
            merge_lock(&base(), &deleted, &changed),
            Err(LockError::Collision {
                path: "registryFileHashes c/MODULE.bazel".to_owned()
            })
        );
    }

    #[test]
    fn a_missing_base_merges_what_the_sides_added() {
        let d = ("d/MODULE.bazel", "h4");
        let ours = lock(&[BASE_HASHES[0], d], &[]);
        let theirs = lock(&BASE_HASHES, &[]);
        assert_eq!(
            merge_lock("", &ours, &theirs),
            Ok(lock(&[BASE_HASHES[0], BASE_HASHES[1], d], &[]))
        );
    }

    #[test]
    fn text_that_is_not_an_object_is_refused() {
        assert_eq!(
            merge_lock(&base(), "[]", &base()),
            Err(LockError::NotObject { side: "ours" })
        );
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::var_os("TEST_TMPDIR")
            .map_or_else(std::env::temp_dir, std::path::PathBuf::from)
            .join(name);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_driver_writes_the_merge_to_the_ours_file_and_keeps_it_on_a_collision() {
        let dir = scratch("lock-merge-driver");
        let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
        let ours = lock(
            &BASE_HASHES,
            &[BASE_EXT[0], ("@@y//:e.bzl%y", &[("general", "d3")])],
        );
        let theirs = lock(&[BASE_HASHES[0]], &BASE_EXT);
        std::fs::write(path("base"), base()).unwrap();
        std::fs::write(path("ours"), &ours).unwrap();
        std::fs::write(path("theirs"), &theirs).unwrap();
        let args: Vec<String> = ["base", "ours", "theirs", "MODULE.bazel.lock"]
            .map(path)
            .into();
        assert_eq!(run_process(&args), 0);
        assert_eq!(
            std::fs::read_to_string(path("ours")).unwrap(),
            lock(
                &[BASE_HASHES[0]],
                &[BASE_EXT[0], ("@@y//:e.bzl%y", &[("general", "d3")])]
            )
        );
        let clash = lock(
            &BASE_HASHES,
            &[BASE_EXT[0], ("@@y//:e.bzl%y", &[("general", "d4")])],
        );
        std::fs::write(path("ours"), &ours).unwrap();
        std::fs::write(path("theirs"), &clash).unwrap();
        assert_eq!(run_process(&args), 1);
        assert_eq!(std::fs::read_to_string(path("ours")).unwrap(), ours);
        assert_eq!(run_process(args.get(..2).unwrap()), 1);
    }
}
