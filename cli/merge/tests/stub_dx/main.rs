use std::env;
use std::fs;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if let Err(error) = fs::write("args", format!("{}\n", args.join(" "))) {
        drop(fs::write("args-error", error.to_string()));
        return ExitCode::from(99);
    }
    let code = env::var("DX_STUB_EXIT")
        .ok()
        .and_then(|text| text.parse::<u8>().ok())
        .unwrap_or(0);
    ExitCode::from(code)
}
