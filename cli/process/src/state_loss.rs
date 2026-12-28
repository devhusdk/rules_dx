#[cfg(test)]
#[path = "state_loss_tests.rs"]
mod state_loss_tests;
use dx_bep::{FailureEvidence, FsArtifacts, collect_failure_evidence};
use std::ffi::OsString;
use std::fs::File;
use std::io::BufReader;

const BEP_FILE: &str = "--build_event_binary_file=";

#[inline]
#[must_use]
pub fn bep_stderr(argv: &[String]) -> Option<String> {
    let path = argv.iter().find_map(|arg| arg.strip_prefix(BEP_FILE))?;
    dx_bep::progress_stderr(opened(path)?).ok()
}

pub(crate) fn bep_evidence(argv: &[OsString]) -> Option<FailureEvidence> {
    let path = argv
        .iter()
        .find_map(|arg| arg.to_str()?.strip_prefix(BEP_FILE))?;
    collect_failure_evidence(opened(path)?, &FsArtifacts).ok()
}

fn opened(path: &str) -> Option<BufReader<File>> {
    File::open(path).ok().map(BufReader::new)
}
