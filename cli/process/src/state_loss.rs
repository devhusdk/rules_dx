#[cfg(test)]
#[path = "state_loss_tests.rs"]
mod state_loss_tests;
use std::fs::File;
use std::io::BufReader;

const BEP_FILE: &str = "--build_event_binary_file=";

#[inline]
#[must_use]
pub fn bep_stderr(argv: &[String]) -> Option<String> {
    let path = argv.iter().find_map(|arg| arg.strip_prefix(BEP_FILE))?;
    let file = File::open(path).ok()?;
    dx_bep::progress_stderr(BufReader::new(file)).ok()
}
