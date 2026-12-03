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
    dropped: &mut usize,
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
        if depth > 1 {
            *dropped += 1;
            return Ok(None);
        }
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
            dropped,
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
        out.push_str(&format!("{inner}{key}: {value}{comma}\n"));
    }
    out.push_str(&"  ".repeat(depth));
    out.push('}');
    out
}

pub fn merge_lock(base: &str, ours: &str, theirs: &str) -> Result<(String, usize), LockError> {
    let base = if base.trim().is_empty() { "{}" } else { base };
    for (side, text) in [("base", base), ("ours", ours), ("theirs", theirs)] {
        if members(text).is_none() {
            return Err(LockError::NotObject { side });
        }
    }
    let mut dropped = 0;
    let merged = merge_value(
        (Some(base), Some(ours), Some(theirs)),
        0,
        &mut Vec::new(),
        &mut dropped,
    )?
    .unwrap_or_else(|| "{}".to_owned());
    serde_json::from_str::<serde_json::Value>(&merged)
        .map_err(|error| LockError::Invalid(error.to_string()))?;
    let text = if ours.ends_with('\n') {
        format!("{merged}\n")
    } else {
        merged
    };
    Ok((text, dropped))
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
    let (text, dropped) = merged;
    std::fs::write(ours, text).map_err(|error| format!("cannot write {ours}: {error}"))?;
    if dropped > 0 {
        dx_error::stdio::eprint_line(format_args!(
            "{name}: dropped {dropped} conflicting entries; run tools/dx check --apply"
        ));
    }
    Ok(())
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

    fn merged(base: &str, ours: &str, theirs: &str) -> Result<(String, usize), LockError> {
        merge_lock(base, ours, theirs)
    }

    fn value(text: &str) -> serde_json::Value {
        serde_json::from_str(text).unwrap()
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
        assert_eq!(merged(&base(), &ours, &theirs), Ok((want.clone(), 0)));
        assert_eq!(merged(&base(), &theirs, &ours), Ok((want, 0)));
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
            let merged = merge_lock(&base(), &hashes(ours_adds), &hashes(theirs_adds))
                .unwrap()
                .0;
            let both: Vec<&str> = ours_adds.iter().chain(theirs_adds).copied().collect();
            assert_eq!(merged, hashes(&both), "{ours_adds:?} {theirs_adds:?}");
        }
    }

    #[test]
    fn entries_both_sides_changed_are_dropped_and_counted() {
        let y = |digest| {
            lock(
                &BASE_HASHES,
                &[BASE_EXT[0], ("@@y//:e.bzl%y", &[("general", digest)])],
            )
        };
        let (ours, theirs) = (y("d3"), y("d4"));
        let (text, dropped) = merge_lock(&base(), &ours, &theirs).unwrap();
        assert_eq!(dropped, 1);
        let mut want = value(&lock(&BASE_HASHES, &[BASE_EXT[0]]));
        want["moduleExtensions"]["@@y//:e.bzl%y"] = serde_json::json!({});
        assert_eq!(value(&text), want);
        assert_eq!(merged(&base(), &ours, &ours), Ok((ours, 0)));
    }

    #[test]
    fn a_delete_beside_an_untouched_entry_wins_and_beside_an_edit_is_dropped() {
        let deleted = lock(&[BASE_HASHES[0]], &BASE_EXT);
        let edited = lock(
            &BASE_HASHES,
            &[BASE_EXT[0], ("@@y//:e.bzl%y", &[("general", "d3")])],
        );
        let want = lock(
            &[BASE_HASHES[0]],
            &[BASE_EXT[0], ("@@y//:e.bzl%y", &[("general", "d3")])],
        );
        assert_eq!(merged(&base(), &deleted, &edited), Ok((want, 0)));
        let changed = lock(&[BASE_HASHES[0], ("c/MODULE.bazel", "h4")], &BASE_EXT);
        let (text, dropped) = merge_lock(&base(), &deleted, &changed).unwrap();
        assert_eq!(dropped, 1);
        assert_eq!(value(&text), value(&deleted));
    }

    #[test]
    fn a_top_level_conflict_is_refused() {
        let other = base().replace("26", "27");
        let older = base().replace("26", "25");
        assert_eq!(
            merged(&base(), &other, &older),
            Err(LockError::Collision {
                path: "lockFileVersion".to_owned()
            })
        );
    }

    #[test]
    fn a_missing_base_merges_what_the_sides_added() {
        let d = ("d/MODULE.bazel", "h4");
        let ours = lock(&[BASE_HASHES[0], d], &[]);
        let theirs = lock(&BASE_HASHES, &[]);
        assert_eq!(
            merged("", &ours, &theirs),
            Ok((lock(&[BASE_HASHES[0], BASE_HASHES[1], d], &[]), 0))
        );
    }

    #[test]
    fn text_that_is_not_an_object_is_refused() {
        assert_eq!(
            merged(&base(), "[]", &base()),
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
    fn the_driver_writes_the_merge_to_the_ours_file_even_on_a_conflict() {
        let dir = scratch("lock-merge-driver");
        let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
        let args: Vec<String> = ["base", "ours", "theirs", "MODULE.bazel.lock"]
            .map(path)
            .into();
        let y = |digest| {
            lock(
                &BASE_HASHES,
                &[BASE_EXT[0], ("@@y//:e.bzl%y", &[("general", digest)])],
            )
        };
        let cases = [
            (
                y("d3"),
                lock(&[BASE_HASHES[0]], &BASE_EXT),
                lock(
                    &[BASE_HASHES[0]],
                    &[BASE_EXT[0], ("@@y//:e.bzl%y", &[("general", "d3")])],
                ),
            ),
            (y("d3"), y("d4"), {
                let mut want = value(&lock(&BASE_HASHES, &[BASE_EXT[0]]));
                want["moduleExtensions"]["@@y//:e.bzl%y"] = serde_json::json!({});
                want.to_string()
            }),
        ];
        for (ours, theirs, want) in cases {
            std::fs::write(path("base"), base()).unwrap();
            std::fs::write(path("ours"), &ours).unwrap();
            std::fs::write(path("theirs"), &theirs).unwrap();
            assert_eq!(run_process(&args), 0);
            let got = std::fs::read_to_string(path("ours")).unwrap();
            assert_eq!(value(&got), value(&want));
        }
        std::fs::write(path("ours"), "[]").unwrap();
        assert_eq!(run_process(&args), 1);
        assert_eq!(std::fs::read_to_string(path("ours")).unwrap(), "[]");
        assert_eq!(run_process(args.get(..2).unwrap()), 1);
    }
}
