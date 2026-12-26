use quality_manifest::problem::Problem;
use std::path::Path;

const SHELLS: &[&str] = &["ash", "bash", "dash", "ksh", "mksh", "sh"];

fn has_shell_shebang(bytes: &[u8]) -> bool {
    let line = bytes.split(|byte| *byte == b'\n').next().unwrap_or(bytes);
    let Some(command) = line
        .strip_prefix(b"#!")
        .and_then(|command| core::str::from_utf8(command).ok())
    else {
        return false;
    };
    let mut words = command
        .split_ascii_whitespace()
        .map(|word| word.rsplit('/').next().unwrap_or(word));
    let program = match words.next() {
        Some("env") => words.find(|word| !word.starts_with('-') && !word.contains('=')),
        program => program,
    };
    program.is_some_and(|name| SHELLS.contains(&name))
}

#[must_use]
pub fn check_script(path: &str, bytes: &[u8]) -> Option<Problem> {
    let shell = Path::new(path).extension().is_some() || has_shell_shebang(bytes);
    (!shell).then(|| {
        Problem::on_file(
            "not-a-shell-script",
            "not checked as shell: the file has no extension and its first line names no shell; start a shell script with a line such as #!/usr/bin/env bash".to_owned(),
        )
    })
}
