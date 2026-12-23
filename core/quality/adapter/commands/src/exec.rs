use dx_host::Os;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::path::Path;

pub const WINDOWS_AMBIENT_KEYS: &[&str] = &["SystemRoot"];

pub const FIXED_ENV: [(&str, &str); 3] = [
    ("TZ", "UTC"),
    ("SOURCE_DATE_EPOCH", "315532800"),
    ("PYTHONHASHSEED", "0"),
];

#[must_use]
pub fn hermetic_env(
    scratch: &Path,
    extra: &[(OsString, OsString)],
    ambient: &[(OsString, OsString)],
) -> Vec<(OsString, OsString)> {
    build_env(scratch, extra, ambient, Os::host())
}

fn fold_env_key(key: &OsStr, os: Os) -> OsString {
    if os == Os::Windows {
        OsString::from(key.to_string_lossy().to_ascii_uppercase())
    } else {
        key.to_owned()
    }
}

fn push_env_once(
    out: &mut Vec<(OsString, OsString)>,
    seen: &mut HashSet<OsString>,
    key: OsString,
    value: OsString,
    os: Os,
) {
    if seen.insert(fold_env_key(&key, os)) {
        out.push((key, value));
    }
}

fn build_env(
    scratch: &Path,
    extra: &[(OsString, OsString)],
    ambient: &[(OsString, OsString)],
    os: Os,
) -> Vec<(OsString, OsString)> {
    let scratch = scratch.as_os_str().to_owned();
    let mut out = Vec::with_capacity(4 + FIXED_ENV.len() + extra.len() + 1);
    let mut seen = HashSet::new();
    for (key, value) in [
        (OsString::from("TMPDIR"), scratch.clone()),
        (OsString::from("TEMP"), scratch.clone()),
        (OsString::from("TMP"), scratch),
        (OsString::from("LANG"), OsString::from("C.UTF-8")),
    ]
    .into_iter()
    .chain(FIXED_ENV.map(|(key, value)| (OsString::from(key), OsString::from(value))))
    {
        push_env_once(&mut out, &mut seen, key, value, os);
    }
    for row in extra {
        let key = &row.0;
        let value = &row.1;
        push_env_once(&mut out, &mut seen, key.clone(), value.clone(), os);
    }
    if os == Os::Windows {
        let kept: Vec<OsString> = WINDOWS_AMBIENT_KEYS
            .iter()
            .map(|key| fold_env_key(OsStr::new(key), Os::Windows))
            .collect();
        for row in ambient {
            let key = &row.0;
            let value = &row.1;
            if kept.contains(&fold_env_key(key, Os::Windows)) {
                push_env_once(&mut out, &mut seen, key.clone(), value.clone(), os);
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "exec_tests.rs"]
mod tests;
