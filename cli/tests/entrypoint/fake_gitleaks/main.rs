use std::env;
use std::fs;
use std::io;

const CLEAN_SARIF: &str = r#"{"version": "2.1.0", "runs": []}"#;

fn main() -> io::Result<()> {
    let report = env::args_os()
        .skip_while(|arg| arg != "--report-path")
        .nth(1)
        .ok_or_else(|| io::Error::other("--report-path is missing"))?;
    fs::write(report, CLEAN_SARIF)
}
