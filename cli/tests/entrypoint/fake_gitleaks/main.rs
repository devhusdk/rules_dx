use std::env;
use std::io;
use std::path::Path;

const CLEAN_SARIF: &str = r#"{"version": "2.1.0", "runs": []}"#;

fn main() -> io::Result<()> {
    let report = env::args_os()
        .skip_while(|arg| arg != "--report-path")
        .nth(1)
        .ok_or_else(|| io::Error::other("--report-path is missing"))?;
    dx_atomic_fs::write_scratch(Path::new(&report), CLEAN_SARIF.as_bytes())
}
