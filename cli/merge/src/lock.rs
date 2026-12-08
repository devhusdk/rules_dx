use dx_error::stdio;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

const UNIT_DEPTH: usize = 3;
const REFRESH: &str = "dx check --apply";

/// `LockError`.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum LockError {
    /// Collision.
    /// Collision.
    #[error("both sides changed {path}")]
    Collision {
        /// Path concerned.
        path: String,
    },
    /// Invalid.
    #[error("the merge is not valid JSON: {0}")]
    Invalid(String),
    /// Str.
    /// Str.
    #[error("{side} is not a JSON object")]
    NotObject {
        /// Side of the merge concerned.
        side: &'static str,
    },
}

type Members<'a> = Vec<(&'a str, &'a str)>;

fn skip_space(text: &str, from: usize) -> usize {
    text.get(from..)
        .map_or(text.len(), |rest| text.len() - rest.trim_start().len())
}

fn string_end(bytes: &[u8], open: usize) -> Option<usize> {
    let mut at = open + 1;
    while let Some(byte) = bytes.get(at) {
        match *byte {
            b'\\' => at += 2,
            b'"' => return Some(at + 1),
            _ => at += 1,
        }
    }
    None
}

fn value_end(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    match *bytes.get(start)? {
        b'"' => string_end(bytes, start),
        b'{' | b'[' => {
            let mut depth = 0usize;
            let mut at = start;
            while let Some(byte) = bytes.get(at) {
                match *byte {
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

fn members(raw: &str) -> Option<Members<'_>> {
    let text = raw.trim();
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
    all.iter()
        .find(|&&(name, _)| name == key)
        .map(|&(_, value)| value)
}

fn key_order<'a>(ours: &Members<'a>, theirs: &Members<'a>) -> Vec<&'a str> {
    let shared = |key: &str| find(ours, key).is_some() && find(theirs, key).is_some();
    let mut gaps: BTreeMap<Option<&str>, Vec<&'a str>> = BTreeMap::new();
    for side in [ours, theirs] {
        let mut anchor: Option<&str> = None;
        for &(key, _) in side {
            if shared(key) {
                anchor = Some(key);
            } else {
                gaps.entry(anchor).or_default().push(key);
            }
        }
    }
    for keys in gaps.values_mut() {
        keys.sort_by_key(|key| plain(key));
        keys.dedup();
    }
    let mut order = gaps.remove(&None).unwrap_or_default();
    for &(key, _) in ours.iter().filter(|&&(key, _)| shared(key)) {
        order.push(key);
        order.extend(gaps.remove(&Some(key)).unwrap_or_default());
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
    let same =
        |item: Option<&str>, right: Option<&str>| item.map(str::trim) == right.map(str::trim);
    if same(ours, theirs) || same(theirs, base) {
        return Ok(ours.map(|text| text.trim().to_owned()));
    }
    if same(ours, base) {
        return Ok(theirs.map(|text| text.trim().to_owned()));
    }
    let objects = match (ours.and_then(members), theirs.and_then(members)) {
        (Some(our_members), Some(their_members)) if depth < UNIT_DEPTH => {
            Some((our_members, their_members))
        }
        _ => None,
    };
    let base_members = match base {
        None => Some(Vec::new()),
        Some(text) => members(text),
    };
    let (Some((our_members, their_members)), Some(base_entries)) = (objects, base_members) else {
        if depth > 1 {
            *dropped += 1;
            return Ok(None);
        }
        return Err(LockError::Collision {
            path: path.join(" "),
        });
    };
    let mut merged = Vec::new();
    for key in key_order(&our_members, &their_members) {
        path.push(plain(key).to_owned());
        let child = merge_value(
            (
                find(&base_entries, key),
                find(&our_members, key),
                find(&their_members, key),
            ),
            depth + 1,
            path,
            dropped,
        )?;
        let _unused = path.pop();
        if let Some(value) = child {
            merged.push((key, value));
        }
    }
    Ok(Some(render(&merged, depth)))
}

fn render(members: &[(&str, String)], depth: usize) -> String {
    if members.is_empty() {
        return "{}".to_owned();
    }
    let inner = "  ".repeat(depth + 1);
    let mut out = String::from("{\n");
    for (at, entry) in members.iter().enumerate() {
        let (key, value) = (entry.0, &entry.1);
        let comma = if at + 1 == members.len() { "" } else { "," };
        out.push_str(&inner);
        out.push_str(key);
        out.push_str(": ");
        out.push_str(value);
        out.push_str(comma);
        out.push('\n');
    }
    out.push_str(&"  ".repeat(depth));
    out.push('}');
    out
}

/// Merge lock.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn merge_lock(base_text: &str, ours: &str, theirs: &str) -> Result<(String, usize), LockError> {
    let base = if base_text.trim().is_empty() {
        "{}"
    } else {
        base_text
    };
    for (side, text) in [("base", base), ("ours", ours), ("theirs", theirs)] {
        if members(text).is_none() {
            return Err(LockError::NotObject { side });
        }
    }
    let version = |text: &str| {
        let all = members(text)?;
        find(&all, "\"lockFileVersion\"").map(|value| value.trim().to_owned())
    };
    let (ours_version, theirs_version) = (version(ours), version(theirs));
    let base_version = version(base);
    if ours_version != theirs_version
        || base_version
            .as_ref()
            .is_some_and(|value| Some(value) != ours_version.as_ref())
    {
        return Err(LockError::Collision {
            path: "lockFileVersion".to_owned(),
        });
    }
    let mut dropped = 0;
    let merged = merge_value(
        (Some(base), Some(ours), Some(theirs)),
        0,
        &mut Vec::new(),
        &mut dropped,
    )?
    .unwrap_or_else(|| "{}".to_owned());
    let _unused = serde_json::from_str::<serde_json::Value>(&merged)
        .map_err(|error| LockError::Invalid(error.to_string()))?;
    let text = if ours.ends_with('\n') {
        format!("{merged}\n")
    } else {
        merged
    };
    Ok((text, dropped))
}

fn read(path: &str) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("cannot read {path}: {error}"))
}

fn merge_files(args: &[String]) -> Result<(), String> {
    let (Some(base), Some(ours), Some(theirs)) = (args.first(), args.get(1), args.get(2)) else {
        return Err("usage: lock_merge <base> <ours> <theirs> [<path>]".to_owned());
    };
    let name = args
        .get(3)
        .and_then(|path| Path::new(path).file_name())
        .and_then(|name| name.to_str())
        .unwrap_or("MODULE.bazel.lock");
    let (text, dropped) = merge_lock(&read(base)?, &read(ours)?, &read(theirs)?)
        .map_err(|error| format!("{name}: {error}; run {REFRESH}"))?;
    fs::write(ours, text).map_err(|error| format!("cannot write {ours}: {error}"))?;
    if dropped > 0 {
        stdio::eprint_line(format_args!(
            "{name}: dropped {dropped} conflicting entries; run {REFRESH}"
        ));
    }
    Ok(())
}

/// Run process.
#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    match merge_files(args) {
        Ok(()) => 0,
        Err(message) => {
            stdio::eprint_line(format_args!("lock_merge: {message}"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::fs;
    use std::path::PathBuf;

    const BASE_HASHES: [(&str, &str); 2] = [("a/MODULE.bazel", "h1"), ("c/MODULE.bazel", "h3")];

    const BASE_EXT: [(&str, &[(&str, &str)]); 2] = [
        ("@@x//:e.bzl%x", &[("general", "d1")]),
        ("@@y//:e.bzl%y", &[("general", "d2")]),
    ];

    const ZIG: &str = "@@rules_zig+//zig:extensions.bzl%zig";

    const ZLS: &str = "@@rules_zig+//zig/zls:extensions.bzl%zls";
    const APPLE: &str = "@@apple_support+//crosstool:setup.bzl%apple_cc_configure_extension";

    fn lock(hashes: &[(&str, &str)], extensions: &[(&str, &[(&str, &str)])]) -> String {
        let entries = |pairs: Vec<String>| {
            if pairs.is_empty() {
                "{}".to_owned()
            } else {
                format!("{{\n{}\n  }}", pairs.join(",\n"))
            }
        };
        let hash_block = entries(
            hashes
                .iter()
                .map(|&(url, hash)| format!("    \"{url}\": \"{hash}\""))
                .collect(),
        );
        let extension_block = entries(
            extensions
                .iter()
                .map(|&(name, factors)| {
                    let inner: Vec<String> = factors
                        .iter()
                        .map(|&(factor, digest)| {
                            format!("        \"{factor}\": {{\n          \"digest\": \"{digest}\"\n        }}")
                        })
                        .collect();
                    format!("    \"{name}\": {{\n{}\n    }}", inner.join(",\n"))
                })
                .collect(),
        );
        format!(
            "{{\n  \"lockFileVersion\": 26,\n  \"registryFileHashes\": {hash_block},\n  \"moduleExtensions\": {extension_block}\n}}\n"
        )
    }

    fn merged(base: &str, ours: &str, theirs: &str) -> Result<(String, usize), LockError> {
        merge_lock(base, ours, theirs)
    }

    fn value(text: &str) -> serde_json::Value {
        serde_json::from_str(text).unwrap()
    }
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
    fn disjoint_edits_keep_the_order_the_refresh_writes() {
        let ext = |zig_digest: &str, zls_digest: &str| {
            let (apple, zig, zls) = (
                [("general", "a1")],
                [("general", zig_digest)],
                [("general", zls_digest)],
            );
            lock(
                &BASE_HASHES,
                &[(APPLE, &apple[..]), (ZIG, &zig[..]), (ZLS, &zls[..])],
            )
        };
        let base = ext("z1", "l1");
        let ours = ext("z2", "l1");
        let theirs = ext("z1", "l2");
        let want = ext("z2", "l2");
        assert!(want.find(ZIG) < want.find(ZLS));
        assert_eq!(merged(&base, &ours, &theirs), Ok((want.clone(), 0)));
        assert_eq!(merged(&base, &theirs, &ours), Ok((want, 0)));
    }

    #[test]
    fn new_keys_in_one_gap_come_out_the_same_whichever_side_is_ours() {
        let with = |keys: &[&str]| {
            let names: Vec<String> = keys
                .iter()
                .map(|key| format!("{key}/MODULE.bazel"))
                .collect();
            let pairs: Vec<(&str, &str)> = names.iter().map(|name| (name.as_str(), "h")).collect();
            lock(&pairs, &BASE_EXT)
        };
        let base = with(&["a", "c"]);
        let cases: [(&[&str], &[&str], &[&str]); 3] = [
            (&["a", "x", "c"], &["a", "y", "c"], &["a", "x", "y", "c"]),
            (&["x", "a", "c"], &["y", "a", "c"], &["x", "y", "a", "c"]),
            (
                &["a", "c", "y", "x"],
                &["a", "c", "z"],
                &["a", "c", "x", "y", "z"],
            ),
        ];
        for (ours_keys, theirs_keys, want_keys) in cases {
            let (ours, theirs, want) = (with(ours_keys), with(theirs_keys), with(want_keys));
            assert_eq!(merged(&base, &ours, &theirs), Ok((want.clone(), 0)));
            assert_eq!(merged(&base, &theirs, &ours), Ok((want, 0)));
        }
    }

    #[test]
    fn a_key_only_theirs_has_lands_after_its_predecessor() {
        let ours = lock(
            &[("a/MODULE.bazel", "h1"), ("c/MODULE.bazel", "h3")],
            &BASE_EXT,
        );
        let theirs = lock(
            &[
                ("a/MODULE.bazel", "h1"),
                ("b/MODULE.bazel", "h2"),
                ("c/MODULE.bazel", "h3"),
            ],
            &BASE_EXT,
        );
        let base = lock(&[("a/MODULE.bazel", "h1")], &BASE_EXT);
        let want = lock(
            &[
                ("a/MODULE.bazel", "h1"),
                ("b/MODULE.bazel", "h2"),
                ("c/MODULE.bazel", "h3"),
            ],
            &BASE_EXT,
        );
        assert_eq!(merged(&base, &ours, &theirs), Ok((want, 0)));
    }

    #[test]
    fn a_lock_file_version_that_differs_is_refused() {
        let at = |version: &str| base().replace("26", version);
        for (base_v, ours_v, theirs_v) in
            [("26", "26", "27"), ("26", "27", "26"), ("26", "27", "27")]
        {
            assert_eq!(
                merged(&at(base_v), &at(ours_v), &at(theirs_v)),
                Err(LockError::Collision {
                    path: "lockFileVersion".to_owned()
                }),
                "{base_v} {ours_v} {theirs_v}"
            );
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
        let extra = ("d/MODULE.bazel", "h4");
        let ours = lock(&[BASE_HASHES[0], extra], &[]);
        let theirs = lock(&BASE_HASHES, &[]);
        assert_eq!(
            merged("", &ours, &theirs),
            Ok((lock(&[BASE_HASHES[0], BASE_HASHES[1], extra], &[]), 0))
        );
    }

    #[test]
    fn text_that_is_not_an_object_is_refused() {
        assert_eq!(
            merged(&base(), "[]", &base()),
            Err(LockError::NotObject { side: "ours" })
        );
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = env::var_os("TEST_TMPDIR")
            .map_or_else(env::temp_dir, PathBuf::from)
            .join(name);
        fs::create_dir_all(&dir).unwrap();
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
            fs::write(path("base"), base()).unwrap();
            fs::write(path("ours"), &ours).unwrap();
            fs::write(path("theirs"), &theirs).unwrap();
            assert_eq!(run_process(&args), 0i32);
            let got = fs::read_to_string(path("ours")).unwrap();
            assert_eq!(value(&got), value(&want));
        }
        fs::write(path("ours"), "[]").unwrap();
        assert_eq!(run_process(&args), 1i32);
        assert_eq!(fs::read_to_string(path("ours")).unwrap(), "[]");
        let newer = base().replace("26", "27");
        fs::write(path("ours"), &newer).unwrap();
        fs::write(path("theirs"), base()).unwrap();
        assert_eq!(run_process(&args), 1i32);
        assert_eq!(fs::read_to_string(path("ours")).unwrap(), newer);
        let two: Vec<String> = args.iter().take(2).cloned().collect();
        assert_eq!(run_process(&two), 1i32);
    }
}
