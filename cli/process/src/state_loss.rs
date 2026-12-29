#[cfg(test)]
#[path = "state_loss_tests.rs"]
mod state_loss_tests;
use dx_bep::{AnalysisLoss, FailureEvidence, FsArtifacts, ServerLoss, collect_failure_evidence};
use dx_process_core::state_loss::{Event, Kind};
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

pub(crate) fn reported(evidence: &FailureEvidence) -> Vec<Event> {
    let server = evidence.server.iter().map(server_event);
    let analysis = evidence.analysis.iter().map(analysis_event);
    server.chain(analysis).collect()
}

fn server_event(loss: &ServerLoss) -> Event {
    match loss {
        ServerLoss::NewOptions(names) => Event::startup_options_changed(names),
        ServerLoss::NewVersion => Event::other_bazel(),
        ServerLoss::Unresponsive => Event::new(
            Kind::ServerRestarted,
            "the running server did not respond".to_owned(),
        ),
    }
}

fn analysis_event(loss: &AnalysisLoss) -> Event {
    let detail = match loss {
        AnalysisLoss::OptionsChanged(names) => return Event::options_changed(names),
        AnalysisLoss::PreviousBuild => "--discard_analysis_cache was used in the previous build",
        AnalysisLoss::Other => "the build configuration has changed",
    };
    Event::new(Kind::AnalysisDiscarded, detail.to_owned())
}

fn opened(path: &str) -> Option<BufReader<File>> {
    File::open(path).ok().map(BufReader::new)
}
