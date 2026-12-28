use super::NETWORK_TIMEOUT;
use super::Tools;
use dx_error::DxError;
use dx_process_core::capture;
use dx_process_core::capture::RunError;
use dx_process_core::capture::RunOptions;
use std::path::Path;
use std::process::Command;

pub(super) fn tail(text: &str) -> String {
    let text_trimmed = text.trim();
    let start = text_trimmed.len().saturating_sub(300);
    (start..=text_trimmed.len())
        .find_map(|i| text_trimmed.get(i..))
        .unwrap_or_default()
        .to_owned()
}

pub(crate) fn program(program: &Path, root: &Path, args: &[&str]) -> Result<String, DxError> {
    let label = format!("{} {}", program.display(), args.join(" "));
    capture::run_checked_with(
        Command::new(program).args(args).current_dir(root),
        NETWORK_TIMEOUT,
        RunOptions::default().with_foreground(),
    )
    .map(|output| output.stdout_text())
    .map_err(|error| failed(&label, error))
}

fn failed(label: &str, error: RunError) -> DxError {
    if let RunError::Failed {
        code,
        signal,
        stderr,
        command: _command,
    } = error
    {
        DxError::failure(
            RunError::Failed {
                code,
                command: label.to_owned(),
                signal,
                stderr: tail(&stderr),
            }
            .to_string(),
        )
    } else {
        DxError::infra(format!("{label}: {error}"))
    }
}

pub(super) fn refused_workflow(stderr: &str) -> bool {
    let text = stderr.to_lowercase();
    text.contains("refusing to allow") && text.contains("workflow")
}

pub(super) fn push(tools: &Tools, root: &Path, branch: &str) -> Result<bool, DxError> {
    let args = ["push", "--force-with-lease", "origin", branch];
    let label = format!("{} {}", tools.git.display(), args.join(" "));
    let result = capture::run_checked_with(
        Command::new(&tools.git).args(args).current_dir(root),
        NETWORK_TIMEOUT,
        RunOptions::default().with_foreground(),
    );
    match result {
        Ok(_) => Ok(true),
        Err(error) if refused_workflow(error.stderr()) => Ok(false),
        Err(error) => Err(failed(&label, error)),
    }
}
