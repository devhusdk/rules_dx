//! Prints one shard of the lint tests listed on stdin: `lint_shard_bin INDEX COUNT`.

use std::env;
use std::io::{self, Read as _, Write as _};
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let (Some(raw_index), Some(raw_count), None) = (args.next(), args.next(), args.next()) else {
        drop(writeln!(io::stderr(), "lint-shard: usage: INDEX COUNT"));
        return ExitCode::FAILURE;
    };
    let (Ok(index), Ok(count)) = (raw_index.parse::<u64>(), raw_count.parse::<u64>()) else {
        drop(writeln!(
            io::stderr(),
            "lint-shard: INDEX and COUNT must be numbers"
        ));
        return ExitCode::FAILURE;
    };
    let mut labels = String::new();
    if let Err(error) = io::stdin().read_to_string(&mut labels) {
        drop(writeln!(
            io::stderr(),
            "lint-shard: cannot read stdin: {error}"
        ));
        return ExitCode::FAILURE;
    }
    match e2e_scope::shard(&labels, index, count) {
        Ok(picked) => {
            for label in picked {
                drop(writeln!(io::stdout(), "{label}"));
            }
            ExitCode::SUCCESS
        }
        Err(message) => {
            drop(writeln!(io::stderr(), "lint-shard: {message}"));
            ExitCode::FAILURE
        }
    }
}
