use dx_adopt::dependency_sets::{Ecosystem, ResolvedSet};
use dx_error::DxError;
use dx_lockfiles::pnpm::{self, PeerState};
use dx_update::backend::{self, Run};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub(super) struct PeerWatch {
    before: BTreeMap<String, PeerState>,
}

impl PeerWatch {
    pub(super) fn take(workspace: &Path, set: &ResolvedSet) -> Self {
        let locks = (set.ecosystem == Ecosystem::Npm).then_some(&set.locks);
        let before = locks
            .into_iter()
            .flatten()
            .map(|lock| (lock.clone(), read(workspace, lock).ok().unwrap_or_default()))
            .collect();
        Self { before }
    }

    pub(super) fn settle(
        &self,
        workspace: &Path,
        head: &dx_process::BazelHead,
        set: &ResolvedSet,
        launch: &mut dyn FnMut(&Run) -> Result<(), DxError>,
    ) -> Result<(), DxError> {
        let (mut unmet, auto_installed) = self.added(workspace)?;
        if !unmet.is_empty() && auto_installed {
            for run in backend::npm_repeer(workspace, head, set)
                .map_err(|error| DxError::failure(error.coded()))?
            {
                launch(&run)?;
            }
            (unmet, _) = self.added(workspace)?;
        }
        if unmet.is_empty() {
            return Ok(());
        }
        Err(DxError::failure(format!(
            "the update leaves peer dependencies unmet: {}; add each to package.json at a version in its range",
            unmet.join(", ")
        )))
    }

    fn added(&self, workspace: &Path) -> Result<(Vec<String>, bool), DxError> {
        let mut added = Vec::new();
        let mut auto_installed = false;
        for (lock, before) in &self.before {
            let after = read(workspace, lock)?;
            auto_installed |= after.auto_installed;
            added.extend(
                after
                    .unmet
                    .iter()
                    .filter(|(pair, _)| !before.unmet.contains_key(*pair))
                    .map(|((dependent, peer), unmet)| {
                        format!(
                            "{dependent} needs {peer} {}, {lock} has {}",
                            unmet.range, unmet.found
                        )
                    }),
            );
        }
        Ok((added, auto_installed))
    }
}

fn read(workspace: &Path, lock: &str) -> Result<PeerState, DxError> {
    let text = fs::read_to_string(workspace.join(lock))
        .map_err(|error| DxError::from_io(format!("cannot read {lock}: {error}"), &error))?;
    pnpm::peer_state(&text).map_err(|error| DxError::failure(format!("{lock}: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lock(vite: &str) -> String {
        format!(
            "lockfileVersion: '9.0'\nsettings:\n  autoInstallPeers: true\npackages:\n  vitest@5.1.2:\n    peerDependencies:\n      vite: '^7.0.0'\nsnapshots:\n  vitest@5.1.2(vite@{vite}):\n    dependencies:\n      vite: {vite}\n"
        )
    }

    #[test]
    fn a_newly_unmet_peer_is_resolved_again_and_reported_when_it_stays() {
        let set = ResolvedSet {
            dir: ".".to_owned(),
            ecosystem: Ecosystem::Npm,
            locks: vec!["pnpm-lock.yaml".to_owned()],
            manifests: vec!["package.json".to_owned()],
            name: "npm".to_owned(),
            repository: None,
            unread: None,
        };
        let cases = [
            ("7.1.0", "5.4.21", "7.1.0", 2, true),
            ("7.1.0", "5.4.21", "5.4.21", 2, false),
            ("5.4.21", "5.4.21", "5.4.21", 0, true),
            ("7.1.0", "7.2.0", "7.2.0", 0, true),
        ];
        for (before, updated, repaired, runs, passes) in cases {
            let workspace = dx_test_scratch::tempdir("npm-peers");
            let path = workspace.path().join("pnpm-lock.yaml");
            fs::write(&path, lock(before)).expect("lock");
            let watch = PeerWatch::take(workspace.path(), &set);
            fs::write(&path, lock(updated)).expect("lock");
            let mut launched = 0;
            let settled = watch.settle(
                workspace.path(),
                &dx_process::BazelHead::default(),
                &set,
                &mut |_| {
                    launched += 1;
                    fs::write(&path, lock(repaired)).expect("lock");
                    Ok(())
                },
            );
            assert_eq!(launched, runs, "{before} {updated} {repaired}");
            assert_eq!(settled.is_ok(), passes, "{before} {updated} {repaired}");
        }
    }
}
