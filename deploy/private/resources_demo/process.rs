//! Demo resource processor that prefixes its input with a marker line.

use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::process::ExitCode;

fn report(message: &str) {
    let _ignored: io::Result<()> = writeln!(io::stderr(), "{message}");
}

fn main() -> ExitCode {
    let mut args: Vec<String> = env::args().skip(1).collect();
    let (Some(output), Some(input)) = (args.pop(), args.pop()) else {
        report("usage: resources_demo_processor [FLAG]... INPUT OUTPUT");
        return ExitCode::from(2);
    };
    let body = match fs::read(&input) {
        Ok(body) => body,
        Err(error) => {
            report(&format!("resources_demo_processor: {input}: {error}"));
            return ExitCode::FAILURE;
        }
    };
    let mut staged = b"DX-RESOURCES-DEMO-V1\n".to_vec();
    staged.extend_from_slice(&body);
    if let Err(error) = fs::write(&output, staged) {
        report(&format!("resources_demo_processor: {output}: {error}"));
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
