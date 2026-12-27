use std::env;
use std::fs::OpenOptions;
use std::io::Write as _;
use std::process::ExitCode;

fn answer(argv: &[String]) -> Option<String> {
    if argv == ["devices"] {
        return Some("List of devices attached\nemulator-5554\tdevice".to_owned());
    }
    let last = argv.last()?;
    if last == "sys.boot_completed" {
        return Some("1".to_owned());
    }
    argv.iter()
        .any(|arg| arg == "resolve-activity")
        .then(|| format!("{last}/.Main"))
}

fn main() -> ExitCode {
    let argv: Vec<String> = env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    if let Some(text) = answer(&argv) {
        println!("{text}");
        return ExitCode::SUCCESS;
    }
    let Some(capture) = env::var_os("ADB_CAPTURE") else {
        eprintln!("fake_adb: ADB_CAPTURE is not set");
        return ExitCode::from(2);
    };
    let written = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&capture)
        .and_then(|mut file| writeln!(file, "{}", argv.join(" ")));
    if let Err(error) = written {
        eprintln!(
            "fake_adb: cannot write {}: {error}",
            capture.to_string_lossy()
        );
        return ExitCode::from(2);
    }
    let code = env::var("ADB_EXIT")
        .ok()
        .map_or(Ok(0), |code| code.parse::<u8>());
    match code {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("fake_adb: ADB_EXIT is not an exit code: {error}");
            ExitCode::from(2)
        }
    }
}
