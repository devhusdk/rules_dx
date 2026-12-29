use alloc::collections::BTreeMap;
use nodejs_semver::{Range, Version};
use yaml_serde::{Mapping, Value};

use super::{documents, mapping, section, split_key, text_key};
use crate::Error;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Unmet {
    pub found: String,
    pub range: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PeerState {
    pub auto_installed: bool,
    pub unmet: BTreeMap<(String, String), Unmet>,
}

#[inline]
pub fn peer_state(text: &str) -> Result<PeerState, Error> {
    let mut state = PeerState::default();
    for value in documents(text)? {
        read(mapping(&value, "pnpm lock")?, &mut state)?;
    }
    Ok(state)
}

fn read(root: &Mapping, state: &mut PeerState) -> Result<(), Error> {
    state.auto_installed |= root
        .get("settings")
        .and_then(|settings| settings.get("autoInstallPeers"))
        .and_then(Value::as_bool)
        == Some(true);
    let mut ranges = BTreeMap::new();
    for (key, detail) in section(root, "packages", "packages")?.into_iter().flatten() {
        let package = text_key(key, "packages")?;
        let Some(peers) = detail.get("peerDependencies").and_then(Value::as_mapping) else {
            continue;
        };
        for (name, range) in peers {
            let place = format!("package '{package}' peerDependencies");
            let peer = text_key(name, &place)?;
            let wanted = text_key(range, &place)?;
            let _previous = ranges
                .entry(package.to_owned())
                .or_insert_with(BTreeMap::new)
                .insert(peer.to_owned(), wanted.to_owned());
        }
    }
    for (key, detail) in section(root, "snapshots", "snapshots")?
        .into_iter()
        .flatten()
    {
        let snapshot = text_key(key, "snapshots")?;
        let Some((name, reference)) = split_key(snapshot) else {
            continue;
        };
        let Some(wanted) = ranges.get(&format!("{name}@{reference}")) else {
            continue;
        };
        for (peer, range) in wanted {
            let resolved = ["dependencies", "optionalDependencies"]
                .iter()
                .find_map(|field| detail.get(*field)?.get(peer.as_str())?.as_str());
            let Some(found) = resolved.and_then(|version| version.split('(').next()) else {
                continue;
            };
            if unmet(range, found) {
                let _previous = state.unmet.insert(
                    (name.to_owned(), peer.clone()),
                    Unmet {
                        found: found.to_owned(),
                        range: range.clone(),
                    },
                );
            }
        }
    }
    Ok(())
}

fn unmet(range: &str, found: &str) -> bool {
    match (Range::parse(range), Version::parse(found)) {
        (Ok(wanted), Ok(version)) => !version.is_prerelease() && !wanted.satisfies(&version),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lock(auto: bool, range: &str, resolved: &str) -> String {
        format!(
            "lockfileVersion: '9.0'\nsettings:\n  autoInstallPeers: {auto}\npackages:\n  vitest@5.1.2:\n    resolution: {{integrity: sha512-a}}\n    peerDependencies:\n      vite: '{range}'\n      jsdom: '*'\nsnapshots:\n  vitest@5.1.2(vite@{resolved}):\n    dependencies:\n      vite: {resolved}\n"
        )
    }

    #[test]
    fn a_resolved_peer_outside_its_range_is_unmet() {
        let cases = [
            (
                "^6.4.0 || ^7.0.0",
                "5.4.21(@types/node@22.0.0)",
                Some("5.4.21"),
            ),
            ("^6.4.0 || ^7.0.0", "7.1.0", None),
            ("^6.4.0", "7.0.0-beta.1", None),
            ("workspace:*", "1.0.0", None),
            ("^1.0.0", "link:../vite", None),
        ];
        for (range, resolved, found) in cases {
            let state = peer_state(&lock(true, range, resolved)).expect("lock");
            let unmet = state
                .unmet
                .get(&("vitest".to_owned(), "vite".to_owned()))
                .map(|peer| peer.found.as_str());
            assert_eq!(unmet, found, "{range} {resolved}");
            assert!(state.auto_installed);
        }
        let manual = peer_state(&lock(false, "*", "1.0.0")).expect("lock");
        assert!(!manual.auto_installed);
    }
}
