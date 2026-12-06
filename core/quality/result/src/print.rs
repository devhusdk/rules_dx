//! The print crate.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

use clap::Parser;
use quality_result::{decode_validated, proto};
use std::fs;
use std::process::ExitCode;
use thiserror as _;

#[derive(Parser, Debug)]
#[command(disable_help_flag = true, disable_version_flag = true)]
struct Cli {
    #[arg(long = "help", short = 'h', action = clap::ArgAction::SetTrue)]
    help: bool,
    #[arg(value_name = "OUT.pb")]
    input: Option<String>,
}

const fn severity_name(value: i32) -> &'static str {
    match value {
        1 => "INFO",
        2 => "WARNING",
        3 => "ERROR",
        _ => "UNKNOWN",
    }
}

const fn capability_name(value: i32) -> &'static str {
    match value {
        1 => "LINT",
        2 => "TYPECHECK",
        3 => "FORMAT",
        4 => "AUDIT",
        5 => "UNUSED",
        _ => "UNKNOWN",
    }
}

const fn convergence_name(value: i32) -> &'static str {
    match value {
        1 => "STABLE",
        2 => "OSCILLATION",
        3 => "ITERATION_LIMIT",
        _ => "UNKNOWN",
    }
}

fn opt_number(value: Option<u64>) -> String {
    value.map_or_else(|| "-".to_owned(), |value| value.to_string())
}

const fn rule_name(rule: &str) -> &str {
    if rule.is_empty() { "-" } else { rule }
}

fn print_diagnostics(prefix: &str, diagnostics: &[proto::Diagnostic]) {
    println!("{prefix} {}", diagnostics.len());
    for diagnostic in diagnostics {
        println!(
            "{prefix} {} {} {} {} {} {} fixable={} {:?}",
            severity_name(diagnostic.severity),
            diagnostic.tool_id,
            rule_name(&diagnostic.rule_id),
            diagnostic.path,
            opt_number(diagnostic.start_byte),
            opt_number(diagnostic.end_byte),
            diagnostic.fixable,
            diagnostic.message,
        );
    }
}

fn main() -> ExitCode {
    dx_output::init_diagnostics(false);
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(error) => {
            let first = error
                .to_string()
                .lines()
                .next()
                .unwrap_or("invalid arguments")
                .to_owned();
            tracing::error!("{first}");
            tracing::error!("usage: print_result OUT.pb");
            return ExitCode::from(2);
        }
    };
    if cli.help {
        tracing::error!("usage: print_result OUT.pb");
        return ExitCode::from(2);
    }
    let Some(path) = cli.input else {
        tracing::error!("usage: print_result OUT.pb");
        return ExitCode::from(2);
    };
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) => {
            tracing::error!("print_result: cannot read {path}: {err}");
            return ExitCode::from(1);
        }
    };
    let result = match decode_validated(&bytes) {
        Ok(result) => result,
        Err(err) => {
            tracing::error!("print_result: invalid result protobuf {path}: {err}");
            return ExitCode::from(1);
        }
    };
    println!("producer {}", result.producer);
    println!("capability {}", capability_name(result.capability));
    println!("stages {}", result.stages.len());
    for stage in &result.stages {
        println!(
            "stage {} classes={} sources={}",
            stage.tool_id,
            stage.class_ids.join(","),
            stage.source_paths.join(","),
        );
    }
    println!("completed_rounds {}", result.completed_rounds);
    println!("convergence {}", convergence_name(result.convergence));
    print_diagnostics("initial", &result.initial_diagnostics);
    print_diagnostics("terminal", &result.terminal_diagnostics);
    println!("replacements {}", result.replacements.len());
    for file in &result.replacements {
        for edit in &file.edits {
            println!(
                "replacement {} {} {} {:?}",
                file.path,
                edit.start_byte,
                edit.end_byte,
                String::from_utf8_lossy(&edit.replacement),
            );
        }
    }
    ExitCode::SUCCESS
}
