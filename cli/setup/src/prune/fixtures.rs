use std::fs;
use std::path::{Path, PathBuf};

use crate::{GenerationId, SetupPair};

use crate::prune::planning::GenerationView;
use crate::prune::records::{SetupRecordView, validate_record};
use dx_atomic_fs::lease::GenerationUse;
use dx_path::state;

pub(crate) fn commit(workspace: &Path, pair: &SetupPair, context: &str) {
    let _outcome = crate::commit_pair(workspace, pair).expect(context);
}

pub(crate) fn digest(tag: char) -> String {
    tag.to_string().repeat(64)
}

pub(crate) fn pair_env_gen(env: char, gen_id: char) -> (String, String, String) {
    let environment = GenerationId::new(&digest(env)).expect("env digest");
    let generated = GenerationId::new(&digest(gen_id)).expect("gen digest");
    let pair = SetupPair {
        environment,
        generated,
    };
    (crate::setup_hex(&pair), digest(env), digest(gen_id))
}

pub(crate) fn record(env: char, gen_id: char) -> SetupRecordView {
    let (hex, environment_hex, generated_hex) = pair_env_gen(env, gen_id);
    validate_record(&hex, &environment_hex, &generated_hex).expect("valid record")
}

pub(crate) fn generation(kind: GenerationUse, tag: char) -> GenerationView {
    GenerationView {
        kind,
        hex: digest(tag),
    }
}

pub(crate) fn setup_pair(env: char, gen_id: char) -> SetupPair {
    SetupPair {
        environment: GenerationId::new(&digest(env)).expect("env digest"),
        generated: GenerationId::new(&digest(gen_id)).expect("gen digest"),
    }
}

pub(crate) fn workspace_of(root: &Path) -> PathBuf {
    root.join("ws")
}

pub(crate) fn two_record_workspace(root: &Path) -> (PathBuf, String, String) {
    let workspace = workspace_of(root);
    let stale = setup_pair('3', '4');
    let current = setup_pair('1', '2');
    commit(&workspace, &stale, "commit stale");
    commit(&workspace, &current, "commit current");
    let dx_dir = state::local_dir(&workspace);
    for (kind, tag) in [
        (GenerationUse::Environment, '1'),
        (GenerationUse::Generated, '2'),
        (GenerationUse::Environment, '3'),
        (GenerationUse::Generated, '4'),
    ] {
        fs::create_dir_all(dx_dir.join(kind.dir_name()).join(digest(tag)))
            .expect("create generation dir");
    }
    let stale_hex = crate::setup_hex(&stale);
    let current_hex = crate::setup_hex(&current);
    (workspace, stale_hex, current_hex)
}

#[cfg(windows)]
pub(crate) fn stage_symlink(target: &Path, link: &Path) {
    std::os::windows::fs::symlink_file(target, link).expect("stage test link");
}

#[cfg(not(windows))]
pub(crate) fn stage_symlink(target: &Path, link: &Path) {
    std::os::unix::fs::symlink(target, link).expect("stage test link");
}
