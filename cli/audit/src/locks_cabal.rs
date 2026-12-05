use crate::locks;
use crate::vuln::LockedPackage;
use dx_error::DxError;

/// Parse cabal freeze.
#[inline]
pub fn parse_cabal_freeze(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let text = locks::strip_bom(input);
    let mut constraints = String::new();
    let mut inside = false;
    for line in text.lines() {
        let indented = line.starts_with([' ', '\t']);
        if let Some(rest) = line.strip_prefix("constraints:") {
            inside = true;
            constraints.push_str(rest);
        } else if inside && indented {
            constraints.push_str(line);
        } else {
            inside = false;
        }
        constraints.push('\n');
    }
    if !text.lines().any(|line| line.starts_with("constraints:")) {
        return Err(DxError::failure("invalid lock: missing constraints"));
    }
    let mut out = Vec::new();
    for entry in constraints.split(',') {
        let entry_trimmed = entry.trim();
        let entry_plain = entry_trimmed.strip_prefix("any.").unwrap_or(entry_trimmed);
        let Some((name, version)) = entry_plain.split_once("==") else {
            continue;
        };
        let (name_trimmed, version_trimmed) = (name.trim(), version.trim());
        if name_trimmed.is_empty()
            || version_trimmed.is_empty()
            || name_trimmed.contains(char::is_whitespace)
        {
            continue;
        }
        out.push(LockedPackage::new("hackage", name_trimmed, version_trimmed));
    }
    out.sort_by(|left, right| (&left.name, &left.version).cmp(&(&right.name, &right.version)));
    out.dedup_by(|later, earlier| earlier.name == later.name && earlier.version == later.version);
    Ok(out)
}

/// Parse stack lock.
#[inline]
pub fn parse_stack_lock(input: &str) -> Result<Vec<LockedPackage>, DxError> {
    let text = locks::strip_bom(input);
    let mut in_packages = false;
    let mut completed = false;
    let mut out = Vec::new();
    for line in text.lines() {
        if !line.is_empty() && !line.starts_with([' ', '\t', '-']) {
            in_packages = line.starts_with("packages:");
            completed = false;
            continue;
        }
        if !in_packages {
            continue;
        }
        let trimmed = line.trim().trim_start_matches("- ").trim();
        match trimmed {
            "completed:" => completed = true,
            "original:" => completed = false,
            _ if completed => {
                if let Some(rest) = trimmed.strip_prefix("hackage:") {
                    let spec = rest.trim().split('@').next().unwrap_or_default();
                    let Some((name, version)) = split_package_version(spec) else {
                        return Err(DxError::failure(format!(
                            "invalid stack.yaml.lock: hackage entry {spec:?}"
                        )));
                    };
                    out.push(LockedPackage::new("hackage", name, version));
                }
            }
            _ => {}
        }
    }
    out.sort_by(|left, right| (&left.name, &left.version).cmp(&(&right.name, &right.version)));
    out.dedup_by(|later, earlier| earlier.name == later.name && earlier.version == later.version);
    Ok(out)
}

fn split_package_version(spec: &str) -> Option<(&str, &str)> {
    let at = spec.rmatch_indices('-').map(|(at, _)| at).find(|&at| {
        spec.get(at.saturating_add(1)..).is_some_and(|version| {
            !version.is_empty() && version.chars().all(|ch| ch.is_ascii_digit() || ch == '.')
        })
    })?;
    if at == 0 {
        return None;
    }
    Some((spec.get(..at)?, spec.get(at.saturating_add(1)..)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vuln;

    fn pins(text: &str) -> Vec<(String, String)> {
        parse_cabal_freeze(text)
            .expect("parsed")
            .into_iter()
            .map(|package| (package.name, package.version))
            .collect()
    }

    #[test]
    fn multi_line_constraints_are_read() {
        let text = "active-repositories: hackage.haskell.org:merge\nconstraints: any.base ==4.20.2.0,\n             any.safe ==0.3.21,\n             any.split ==0.2.5\nindex-state: hackage.haskell.org 2026-09-30T23:43:34Z\n";
        assert_eq!(
            pins(text),
            [
                ("base".to_owned(), "4.20.2.0".to_owned()),
                ("safe".to_owned(), "0.3.21".to_owned()),
                ("split".to_owned(), "0.2.5".to_owned())
            ]
        );
    }

    #[test]
    fn flags_and_installed_packages_are_skipped() {
        let text = "constraints: any.aeson ==2.2.3.0,\n             aeson +ordered-keymap,\n             any.foo -bar +baz,\n             any.ghc installed,\n             any.text ==2.1.2\n";
        assert_eq!(
            pins(text),
            [
                ("aeson".to_owned(), "2.2.3.0".to_owned()),
                ("text".to_owned(), "2.1.2".to_owned())
            ]
        );
    }

    #[test]
    fn a_pinned_package_with_a_known_advisory_is_reported() {
        let locked =
            parse_cabal_freeze("constraints: any.xml-conduit ==1.9.1.0\n").expect("parsed");
        let snapshot = r#"[{"id":"OSV-TEST-hackage","modified":"2026-09-18T00:00:00Z","affected":[{"package":{"ecosystem":"Hackage","name":"xml-conduit"},"ranges":[{"type":"ECOSYSTEM","events":[{"introduced":"0"},{"fixed":"1.9.1.1"}]}]}]}]"#;
        let advisories = vuln::parse_snapshot(snapshot).expect("snapshot");
        let (findings, _) = vuln::match_packages(&locked, &advisories);
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn missing_constraints_is_an_error() {
        let error = parse_cabal_freeze("index-state: x\n").expect_err("error");
        assert!(error.message().contains("missing constraints"), "{error}");
    }

    #[test]
    fn stack_lock_reads_completed_hackage_entries() {
        let text = "packages:\n- completed:\n    hackage: acme-1.2.3@sha256:aa,100\n    pantry-tree:\n      size: 1\n  original:\n    hackage: acme-1.2\nsnapshots:\n- completed:\n    url: https://x\n";
        let found = parse_stack_lock(text).expect("parsed");
        let pairs: Vec<_> = found
            .iter()
            .map(|package| (package.name.as_str(), package.version.as_str()))
            .collect();
        assert_eq!(pairs, [("acme", "1.2.3")]);
    }
}
