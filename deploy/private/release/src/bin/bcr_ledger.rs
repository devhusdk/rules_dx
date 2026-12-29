use std::env;
use std::io::{self, Write as _};
use std::process;

use dx_release_tools::{bcr_submit_record, ledger_exit, render_ledger};

#[derive(Debug, thiserror::Error)]
#[error("usage: bcr_ledger <subject> <result> <pr_url>")]
struct Usage;

fn run(args: &[String]) -> Result<(String, i32), Usage> {
    let [_, subject, result, pr_url] = args else {
        return Err(Usage);
    };
    let records = [bcr_submit_record(subject, result, pr_url)];
    Ok((render_ledger(&records), ledger_exit(&records)))
}

fn main() {
    match run(&env::args().collect::<Vec<_>>()) {
        Ok((text, code)) => {
            drop(write!(io::stdout(), "{text}"));
            process::exit(code);
        }
        Err(usage) => {
            drop(writeln!(io::stderr(), "{usage}"));
            process::exit(2i32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::run;

    fn args(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| (*part).to_owned()).collect()
    }

    #[test]
    fn a_bcr_pull_request_is_recorded_as_executed() {
        let url = "https://github.com/bazelbuild/bazel-central-registry/pull/9";
        let (text, code) =
            run(&args(&["bcr_ledger", "rules_dx@1.2.3", "success", url])).expect("ledger");
        assert_eq!(code, 0i32);
        assert!(text.contains("\"state\": \"executed\""));
    }

    #[test]
    fn a_failed_job_exits_nonzero() {
        let (text, code) =
            run(&args(&["bcr_ledger", "rules_dx@1.2.3", "failure", ""])).expect("ledger");
        assert_eq!(code, 1i32);
        assert!(text.contains("\"state\": \"failed\""));
    }

    #[test]
    fn a_skipped_bcr_job_is_not_authorized_and_exits_zero() {
        let (text, code) =
            run(&args(&["bcr_ledger", "rules_dx@1.2.3", "skipped", ""])).expect("ledger");
        assert_eq!(code, 0i32);
        assert!(text.contains("\"state\": \"not-authorized\""), "{text}");
    }

    #[test]
    fn wrong_argument_count_is_a_usage_error() {
        let usage = run(&args(&["bcr_ledger"])).expect_err("usage");
        assert_eq!(
            usage.to_string(),
            "usage: bcr_ledger <subject> <result> <pr_url>"
        );
    }
}
