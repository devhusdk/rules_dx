use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::Path;
use std::process::ExitCode;

fn fail(message: &str) -> ExitCode {
    eprintln!("dx-ci: {message}");
    ExitCode::FAILURE
}

fn get(name: &str) -> String {
    env::var(name).unwrap_or_default()
}

fn deployables() -> ExitCode {
    match input_validation::validate_deployables(&get(input_validation::DEPLOYABLES_ENV)) {
        Ok(labels) => {
            for label in labels {
                println!("{label}");
            }
            ExitCode::SUCCESS
        }
        Err(message) => fail(&message),
    }
}

fn aggregate() -> ExitCode {
    let path = get(input_validation::JOBS_ENV);
    let jobs = match fs::read_to_string(&path) {
        Ok(jobs) => jobs,
        Err(error) => {
            return fail(&format!(
                "cannot read the jobs of this run from {}={path}: {error}",
                input_validation::JOBS_ENV
            ));
        }
    };
    let run = input_validation::Run {
        check_run_id: &get(input_validation::CHECK_RUN_ENV),
        jobs: &jobs,
        needs: &get(input_validation::NEEDS_ENV),
        platforms: &get(input_validation::PLATFORMS_ENV),
        superseded_passes: get(input_validation::SUPERSEDED_PASSES_ENV) == "true",
    };
    match input_validation::aggregate(&run) {
        Ok(notices) => {
            for notice in &notices {
                println!("::notice title=dx-ci::{notice}");
            }
            ExitCode::SUCCESS
        }
        Err(messages) => {
            for message in &messages {
                eprintln!("dx-ci: {message}");
            }
            ExitCode::FAILURE
        }
    }
}

fn nested_profiles() -> ExitCode {
    let profiles = get(input_validation::PROFILE_DIR_ENV);
    if profiles.is_empty() {
        return fail(&format!("{} is unset", input_validation::PROFILE_DIR_ENV));
    }
    match input_validation::collect_nested_profiles(Path::new("."), Path::new(&profiles)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(problems) => {
            for problem in &problems {
                println!("::warning title=nested profiles::{problem}");
            }
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    match env::args().nth(1).as_deref() {
        Some("deployables") => return deployables(),
        Some("aggregate") => return aggregate(),
        Some("nested-profiles") => return nested_profiles(),
        _ => {}
    }
    let validated = match input_validation::validate(get) {
        Ok(validated) => validated,
        Err(messages) => {
            for message in &messages {
                eprintln!("dx-ci: {message}");
            }
            return ExitCode::FAILURE;
        }
    };
    let path = get("GITHUB_OUTPUT");
    if path.is_empty() {
        return fail("GITHUB_OUTPUT is unset, so the validated inputs cannot reach the jobs.");
    }
    let text: String = validated
        .outputs
        .iter()
        .map(|(key, value)| {
            if value.contains('\n') {
                format!("{key}<<DX_EOF\n{value}\nDX_EOF\n")
            } else {
                format!("{key}={value}\n")
            }
        })
        .collect();
    let written = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .and_then(|mut file| file.write_all(text.as_bytes()));
    if let Err(error) = written {
        return fail(&format!("cannot write {path}: {error}"));
    }
    for line in &validated.summary {
        println!("{line}");
    }
    ExitCode::SUCCESS
}
