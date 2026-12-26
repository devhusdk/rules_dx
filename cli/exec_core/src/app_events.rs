use crate::common::{bazel_exit_event, emit_built};
use dx_error::code::ErrorCode;
use dx_output::{OutputError, check_correlation, operation_event, with_correlation};
use serde_json::Value;
use std::io::Write;

const CORRELATION_LIMIT: usize = 128;
const DIGEST_CHARS: usize = 16;

#[inline]
#[must_use]
pub fn target_correlation(prefix: &str, target: &str) -> String {
    let plain = format!("{prefix}:{target}");
    if check_correlation(&plain).is_ok() {
        return plain;
    }
    let room = CORRELATION_LIMIT
        .saturating_sub(prefix.len())
        .saturating_sub(":-".len())
        .saturating_sub(DIGEST_CHARS);
    let mapped: String = target
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '/' | '_' | ':' | '.' | '-') {
                ch
            } else {
                '_'
            }
        })
        .take(room)
        .collect();
    let digest: String = dx_digest::sha256_hex(target.as_bytes())
        .chars()
        .take(DIGEST_CHARS)
        .collect();
    format!("{prefix}:{mapped}-{digest}")
}

#[inline]
pub fn emit_target_operation(
    out: &mut dyn Write,
    command: &str,
    target: &str,
    correlation: &str,
) -> Result<(), i32> {
    let scope = [target.to_owned()];
    emit_built(
        out,
        operation_event(command, "execute", Some(&scope))
            .and_then(|event| with_correlation(event, correlation)),
    )
}

#[inline]
pub fn application_failed_event(
    target: &str,
    correlation: &str,
    code: i32,
    signal: Option<i32>,
) -> Result<Value, OutputError> {
    let message = match signal {
        Some(signo) => format!("bazel run {target} terminated by signal {signo}"),
        None => format!("bazel run {target} exited {code} (see stderr diagnostics)"),
    };
    let event = bazel_exit_event(ErrorCode::ApplicationFailed, &message, code, "execute")?;
    with_correlation(event, correlation)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_correlation_is_always_valid() {
        assert_eq!(target_correlation("run", "//app:bin"), "run://app:bin");
        let long = format!("//{}:bin", "a".repeat(200));
        for prefix in ["run", "deploy"] {
            for target in ["@repo//x", "@repo//x:y+z", "//app:bin~tag", long.as_str()] {
                let correlation = target_correlation(prefix, target);
                check_correlation(&correlation)
                    .unwrap_or_else(|error| panic!("{target}: {error:?}"));
                assert!(
                    correlation.starts_with(&format!("{prefix}:")),
                    "{correlation}"
                );
            }
        }
        assert_eq!(
            target_correlation("run", "@repo//x").strip_prefix("run:_repo//x-"),
            dx_digest::sha256_hex(b"@repo//x").get(..16)
        );
        assert_ne!(
            target_correlation("run", "@a//x"),
            target_correlation("run", "+a//x")
        );
    }
}
