use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::process::ExitCode;

use dx_plan::args::Command;
use dx_plan::plan::registry::{aspect_requirements, spec};
use serde_json::{Value, json};

fn entries(commands: &[Command]) -> Value {
    let mut seen: Vec<&str> = Vec::new();
    for command in commands {
        for aspect in spec(*command).aspects {
            if !seen.contains(aspect) {
                seen.push(aspect);
            }
        }
    }
    seen.into_iter()
        .map(|aspect| json!({"aspect": aspect, "requires": aspect_requirements(aspect)}))
        .collect()
}

fn docs() -> Value {
    let languages = dx_families::docs_languages()
        .iter()
        .map(|files| (files, json!([files.languages])));
    dx_families::core_docs()
        .iter()
        .map(|files| (files, json!([])))
        .chain(languages)
        .flat_map(|(files, requires)| {
            files
                .labels()
                .into_iter()
                .map(move |aspect| json!({"aspect": aspect, "requires": requires}))
        })
        .collect()
}

fn main() -> ExitCode {
    let Some(out) = env::args().nth(1) else {
        writeln!(io::stderr().lock(), "usage: guard_inputs <out.json>").unwrap_or_default();
        return ExitCode::FAILURE;
    };
    let table = json!({
        "check": entries(&[Command::Format, Command::Lint, Command::Typecheck]),
        "docs": docs(),
    });
    match fs::write(&out, format!("{table:#}\n")) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            writeln!(io::stderr().lock(), "guard_inputs: {out}: {error}").unwrap_or_default();
            ExitCode::FAILURE
        }
    }
}
