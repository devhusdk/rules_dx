#![deny(clippy::indexing_slicing, clippy::string_slice)]

//! BCR ledger entry point.

use std::env;
use std::io::{self, Write as _};
use std::process;

use dx_release_tools::{bcr_submit_record, ledger_exit, render_ledger};

fn run(args: &[String]) -> (String, i32) {
    let &[_, ref subject, ref result, ref pr_url] = args else {
        return (
            "usage: bcr_ledger <subject> <result> <pr_url>\n".to_owned(),
            2_i32,
        );
    };
    let records = [bcr_submit_record(subject, result, pr_url)];
    (render_ledger(&records), ledger_exit(&records))
}

// LCOV_EXCL_START - reason: process shim, issue: 1055
fn main() {
    let (text, code) = run(&env::args().collect::<Vec<_>>());
    drop(write!(io::stdout(), "{text}"));
    process::exit(code);
}
// LCOV_EXCL_STOP - reason: end process shim, issue: 1055

#[cfg(test)]
mod tests {
    use super::run;

    fn args(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| (*part).to_owned()).collect()
    }

    #[test]
    fn a_bcr_pull_request_is_recorded_as_executed() {
        let url = "https://github.com/bazelbuild/bazel-central-registry/pull/9";
        let (text, code) = run(&args(&["bcr_ledger", "rules_dx@1.2.3", "success", url]));
        assert_eq!(code, 0_i32);
        assert!(text.contains("\"state\": \"executed\""));
    }

    #[test]
    fn a_failed_job_exits_nonzero() {
        let (text, code) = run(&args(&["bcr_ledger", "rules_dx@1.2.3", "failure", ""]));
        assert_eq!(code, 1_i32);
        assert!(text.contains("\"state\": \"failed\""));
    }

    #[test]
    fn a_skipped_bcr_job_is_not_authorized_and_exits_zero() {
        let (text, code) = run(&args(&["bcr_ledger", "rules_dx@1.2.3", "skipped", ""]));
        assert_eq!(code, 0_i32);
        assert!(text.contains("\"state\": \"not-authorized\""), "{text}");
    }

    #[test]
    fn wrong_argument_count_is_a_usage_error() {
        assert_eq!(run(&args(&["bcr_ledger"])).1, 2_i32);
    }
}
