use core::fmt::Arguments;
use core::sync::atomic::AtomicU8;
use core::sync::atomic::Ordering;
use std::env;
use std::io;
use std::io::Write;
/// The default log filter.
pub const DEFAULT_LOG_FILTER: &str = "warn";
/// The verbose log filter.
pub const VERBOSE_LOG_FILTER: &str = "info";

static COLOR_OVERRIDE: AtomicU8 = AtomicU8::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
/// The color mode.
pub enum ColorMode {
    /// The always case.
    Always,
    #[default]
    /// The auto case.
    Auto,
    /// The never case.
    Never,
}

impl ColorMode {
    #[must_use]
    /// Implements as str.
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Always => "always",
            Self::Never => "never",
        }
    }

    /// Implements parse.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub fn parse(text: &str) -> Result<Self, crate::OutputError> {
        match text {
            "auto" => Ok(Self::Auto),
            "always" => Ok(Self::Always),
            "never" => Ok(Self::Never),
            _ => Err(crate::OutputError::BadColor {
                value: text.to_owned(),
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// The excerpt.
pub struct Excerpt {
    /// The text.
    pub text: String,
    /// The truncated.
    pub truncated: bool,
}

/// Implements set color override.
#[inline]
pub fn set_color_override(mode: ColorMode) {
    let value = match mode {
        ColorMode::Auto => 0,
        ColorMode::Always => 1,
        ColorMode::Never => 2,
    };
    COLOR_OVERRIDE.store(value, Ordering::SeqCst);
}

/// Implements color override.
#[inline]
pub fn color_override() -> ColorMode {
    match COLOR_OVERRIDE.load(Ordering::SeqCst) {
        1 => ColorMode::Always,
        2 => ColorMode::Never,
        _ => ColorMode::Auto,
    }
}

/// Implements init diagnostics.
#[inline]
pub fn init_diagnostics(verbose: bool) {
    use tracing_subscriber::{EnvFilter, fmt};
    let filter = EnvFilter::new(if verbose {
        VERBOSE_LOG_FILTER
    } else {
        DEFAULT_LOG_FILTER
    });
    drop(
        fmt()
            .with_env_filter(filter)
            .with_writer(io::stderr)
            .with_ansi(color_enabled())
            .try_init(),
    );
    tracing::debug!(verbose, "dx diagnostics initialised");
}

#[must_use]
/// Implements colors allowed.
#[inline]
pub const fn colors_allowed(no_color_present: bool, tty: bool) -> bool {
    colors_allowed_for(ColorMode::Auto, no_color_present, tty)
}

#[must_use]
/// Implements colors allowed for.
#[inline]
pub const fn colors_allowed_for(mode: ColorMode, no_color_present: bool, tty: bool) -> bool {
    match mode {
        ColorMode::Always => true,
        ColorMode::Never => false,
        ColorMode::Auto => !no_color_present && tty,
    }
}

#[must_use]
/// Implements color enabled for.
#[inline]
pub fn color_enabled_for(mode: ColorMode) -> bool {
    match mode {
        ColorMode::Auto => {
            colors_allowed_for(mode, no_color_present(), console::colors_enabled_stderr())
        }
        other @ (ColorMode::Always | ColorMode::Never) => colors_allowed_for(other, false, false),
    }
}

fn no_color_present() -> bool {
    env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty())
}

#[must_use]
/// Implements color enabled.
#[inline]
pub fn color_enabled() -> bool {
    color_enabled_for(color_override())
}

#[must_use]
/// Implements stdout is terminal.
#[inline]
pub fn stdout_is_terminal() -> bool {
    use std::io::IsTerminal as _;
    io::stdout().is_terminal()
}

#[must_use]
/// Implements truncate line.
#[inline]
pub fn truncate_line(line: &str, limit: usize) -> String {
    if line.len() <= limit {
        return line.to_owned();
    }
    let head = (0..=limit)
        .rev()
        .find_map(|end| line.get(..end))
        .unwrap_or_default();
    format!("{head}...")
}

#[must_use]
/// Implements first diagnostic line.
#[inline]
pub fn first_diagnostic_line(bytes: &[u8], limit: usize, fallback: &str) -> String {
    let text = String::from_utf8_lossy(bytes);
    match text.lines().map(str::trim).find(|line| !line.is_empty()) {
        Some(line) => truncate_line(line, limit),
        None => fallback.to_owned(),
    }
}

#[must_use]
/// Implements diagnostic excerpt.
#[inline]
pub fn diagnostic_excerpt(bytes: &[u8], max_lines: usize, max_bytes: usize) -> Option<Excerpt> {
    const HEAD_AFTER: usize = 5;
    let raw = String::from_utf8_lossy(bytes);
    let lines: Vec<&str> = raw
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty())
        .collect();
    if lines.is_empty() || max_lines == 0 {
        return None;
    }
    let n = lines.len();
    let plain_start = n.saturating_sub(max_lines);
    let split = lines
        .iter()
        .position(|line| line.trim_start().starts_with("ERROR:"))
        .and_then(|item| {
            let head_len = (HEAD_AFTER + 1).min(n - item);
            let tail_len = max_lines.checked_sub(head_len + 1)?;
            let tail_start = n - tail_len.min(n);
            (n > max_lines && item + head_len < tail_start).then_some((item, head_len, tail_start))
        });
    let (mut head, mut tail, mut truncated) = match split {
        Some((end, head_len, tail_start)) => (
            lines.get(end..end + head_len).unwrap_or_default().to_vec(),
            lines.get(tail_start..).unwrap_or_default().to_vec(),
            true,
        ),
        None => (
            Vec::new(),
            lines.get(plain_start..).unwrap_or_default().to_vec(),
            plain_start > 0,
        ),
    };
    let gap = split.is_some();
    let joined = |leading: &[&str], trailing: &[&str]| {
        let mut all: Vec<&str> = leading.to_vec();
        if gap && !trailing.is_empty() {
            all.push("...");
        }
        all.extend_from_slice(trailing);
        all.join("\n")
    };
    while tail.len() > usize::from(!gap) && joined(&head, &tail).len() > max_bytes {
        let _unused1 = tail.remove(0);
        truncated = true;
    }
    while head.len() > 1 && joined(&head, &tail).len() > max_bytes {
        let _unused2 = head.pop();
        truncated = true;
    }
    let mut text = joined(&head, &tail);
    if text.len() > max_bytes {
        text = truncate_line(&text, max_bytes.saturating_sub(3));
        if text.len() > max_bytes {
            "..."
                .get(..max_bytes)
                .unwrap_or_default()
                .clone_into(&mut text);
        }
        truncated = true;
    }
    Some(Excerpt { text, truncated })
}

/// Implements init diagnostics with color.
#[inline]
pub fn init_diagnostics_with_color(verbose: bool, color: ColorMode) {
    set_color_override(color);
    init_diagnostics(verbose);
}

/// Implements write stderr.
#[inline]
pub fn write_stderr(err: &mut dyn Write, text: Arguments<'_>) {
    if let Err(error) = err.write_fmt(text) {
        tracing::info!(%error, "stderr write failed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::fmt::Write as _;
    use std::fs;
    use std::io::Error;
    use std::io::ErrorKind;
    use std::io::Result;
    use std::io::Write;
    use std::path::Path;
    use std::process;
    use std::process::Command;

    const INIT_TEST_PATH: &str =
        "diagnostics::tests::diagnostics_init_filters_levels_and_follows_color_gate";

    struct BrokenWriter;

    impl Write for BrokenWriter {
        fn flush(&mut self) -> Result<()> {
            Err(Error::other("closed"))
        }

        fn write(&mut self, _: &[u8]) -> Result<usize> {
            Err(Error::other("closed"))
        }
    }

    fn discard(path: &Path) {
        if let Err(error) = fs::remove_file(path)
            && error.kind() != ErrorKind::NotFound
        {
            panic!("cannot remove {}: {error}", path.display());
        }
    }

    #[test]
    fn write_stderr_writes_the_text_unchanged() {
        let mut err = Vec::new();
        write_stderr(&mut err, format_args!("dx: {} {}\n", "a", 1i32));
        assert_eq!(err, b"dx: a 1\n");
    }

    #[test]
    fn write_stderr_on_a_failing_writer_returns() {
        write_stderr(&mut BrokenWriter, format_args!("dx: lost\n"));
    }

    #[test]
    fn excerpt_keeps_the_first_error_and_the_tail() {
        let mut stderr = String::from("INFO: start\nERROR: boom\n");
        for i in 0i32..50i32 {
            writeln!(stderr, "line {i}").expect("write");
        }
        let got = diagnostic_excerpt(stderr.as_bytes(), 20, 4096).expect("excerpt");
        let lines: Vec<&str> = got.text.lines().collect();
        assert_eq!(lines.len(), 20);
        assert_eq!(lines[0], "ERROR: boom");
        assert_eq!(lines[5], "line 4");
        assert_eq!(lines[6], "...");
        assert_eq!(lines[19], "line 49");
        assert!(got.truncated);
    }

    #[test]
    fn excerpt_without_error_is_the_plain_tail() {
        let mut stderr = String::new();
        for i in 0i32..50i32 {
            writeln!(stderr, "line {i}").expect("write");
        }
        let got = diagnostic_excerpt(stderr.as_bytes(), 20, 4096).expect("excerpt");
        assert_eq!(got.text.lines().count(), 20);
        assert!(got.text.starts_with("line 30"));
        assert!(!got.text.contains("..."));
        assert!(got.truncated);
    }

    #[test]
    fn excerpt_error_near_the_tail_is_the_plain_tail() {
        let mut stderr = String::new();
        for i in 0i32..30i32 {
            writeln!(stderr, "line {i}").expect("write");
        }
        stderr.push_str("ERROR: late\nafter\n");
        let got = diagnostic_excerpt(stderr.as_bytes(), 20, 4096).expect("excerpt");
        assert_eq!(got.text.lines().count(), 20);
        assert!(!got.text.contains("..."));
        assert!(got.text.contains("ERROR: late"));
    }

    #[test]
    fn excerpt_byte_cap_keeps_the_error_line() {
        let mut stderr = String::from("ERROR: boom\n");
        for i in 0i32..50i32 {
            writeln!(stderr, "line number {i}").expect("write");
        }
        let got = diagnostic_excerpt(stderr.as_bytes(), 20, 60).expect("excerpt");
        assert!(got.text.len() <= 60);
        assert!(got.text.starts_with("ERROR: boom"));
        assert!(got.truncated);
        let tiny = diagnostic_excerpt(stderr.as_bytes(), 20, 5).expect("excerpt");
        assert!(tiny.text.len() <= 8);
        assert!(tiny.truncated);
    }

    #[test]
    fn excerpt_text_never_exceeds_the_byte_cap() {
        let stderr = format!("ERROR: {}\n", "x".repeat(200));
        for max_bytes in 0..=12 {
            let got = diagnostic_excerpt(stderr.as_bytes(), 20, max_bytes).expect("excerpt");
            assert!(
                got.text.len() <= max_bytes,
                "max_bytes {max_bytes}: {:?}",
                got.text
            );
            assert!(got.truncated);
        }
        let got = diagnostic_excerpt(stderr.as_bytes(), 20, 10).expect("excerpt");
        assert_eq!(got.text, "ERROR: ...");
    }

    #[test]
    fn a_short_line_is_returned_unchanged() {
        assert_eq!(truncate_line("", 8), "");
        assert_eq!(truncate_line("short", 8), "short");
        assert_eq!(truncate_line("exactly8", 8), "exactly8");
        assert_eq!(truncate_line("anything", 0), "...");
    }

    #[test]
    fn truncation_stops_on_a_char_boundary() {
        for wide in ["\u{e9}", "\u{20ac}", "\u{1f30d}"] {
            let mut line = "x".repeat(7);
            line.push_str(wide);
            line.push_str("yyyyyyyyyyy");
            assert!(line.len() > 8, "line must exceed the limit: {line:?}");
            let got = truncate_line(&line, 8);
            assert_eq!(got, "xxxxxxx...", "wide: {wide:?}");
            let kept = got.strip_suffix("...").expect("truncated");
            assert!(kept.len() <= 8, "budget: {}", kept.len());
            assert!(
                line.len() - kept.len() >= wide.len(),
                "the straddling char is dropped whole: {wide:?}"
            );
        }
    }

    #[test]
    fn truncation_keeps_a_char_that_ends_on_the_limit() {
        for (wide, limit) in [("\u{e9}", 9), ("\u{20ac}", 10), ("\u{1f30d}", 11)] {
            let mut line = "x".repeat(7);
            line.push_str(wide);
            assert_eq!(line.len(), limit);
            assert_eq!(truncate_line(&line, limit), line, "wide: {wide:?}");
        }
    }

    #[test]
    fn truncation_budget_counts_bytes_of_whole_chars() {
        let line = "\u{e9}".repeat(64);
        assert_eq!(line.len(), 128);
        assert_eq!(truncate_line(&line, 128), line);
        assert_eq!(
            truncate_line(&line, 127),
            format!("{}...", "\u{e9}".repeat(63))
        );
        assert_eq!(truncate_line(&line, 1), "...");
    }

    #[test]
    fn the_first_diagnostic_line_skips_the_blank_leading_ones() {
        assert_eq!(
            first_diagnostic_line(b"  ERROR: broken\nmore", 300, "none"),
            "ERROR: broken"
        );
        assert_eq!(
            first_diagnostic_line(b"\n\nfatal: bad object\n", 300, "none"),
            "fatal: bad object"
        );
        assert_eq!(first_diagnostic_line(b"\n  \n", 300, "none"), "none");
        assert_eq!(first_diagnostic_line(b"", 300, "none"), "none");
        assert_eq!(first_diagnostic_line(b"   ", 300, "none"), "none");
    }

    #[test]
    fn the_first_diagnostic_line_stops_on_a_char_boundary_of_its_own_limit() {
        let mut stderr = "x".repeat(298);
        stderr.push('\u{20ac}');
        stderr.push_str("ERROR: /home/u/pkg/BUILD.bazel");
        let got = first_diagnostic_line(stderr.as_bytes(), 300, "none");
        assert_eq!(got, format!("{}...", "x".repeat(298)));
        assert!(got.len() <= 303, "bounded: {}", got.len());

        let short = first_diagnostic_line(&[b'y'; 400], 300, "none");
        assert_eq!(short, format!("{}...", "y".repeat(300)));
        assert_eq!(first_diagnostic_line(b"tiny", 300, "none"), "tiny");
    }

    #[test]
    fn the_excerpt_keeps_the_tail_past_leading_progress_text() {
        let stderr = b"Loading: 0 packages loaded\n\nAnalyzing: target\nERROR: no such target '//pkg:zz'\nERROR: Evaluation of query failed\n";
        let excerpt = diagnostic_excerpt(stderr, 20, 4096).expect("excerpt");
        assert!(!excerpt.truncated);
        assert_eq!(
            excerpt.text,
            "Loading: 0 packages loaded\nAnalyzing: target\nERROR: no such target '//pkg:zz'\nERROR: Evaluation of query failed"
        );
        let short_excerpt = diagnostic_excerpt(stderr, 2, 4096).expect("excerpt");
        assert!(short_excerpt.truncated);
        assert_eq!(
            short_excerpt.text,
            "ERROR: no such target '//pkg:zz'\nERROR: Evaluation of query failed"
        );
    }

    #[test]
    fn the_excerpt_is_bounded_in_bytes_and_marks_truncation() {
        let stderr = format!("{}\nERROR: last\n", "x".repeat(100));
        let excerpt = diagnostic_excerpt(stderr.as_bytes(), 20, 50).expect("excerpt");
        assert_eq!(excerpt.text, "ERROR: last");
        assert!(excerpt.truncated);
        let long = format!("ERROR: {}", "\u{20ac}".repeat(40));
        let long_excerpt = diagnostic_excerpt(long.as_bytes(), 20, 50).expect("excerpt");
        assert!(long_excerpt.truncated);
        assert!(long_excerpt.text.len() <= 53, "{}", long_excerpt.text);
        assert!(long_excerpt.text.ends_with("..."));
    }

    #[test]
    fn an_empty_or_blank_output_has_no_excerpt() {
        assert_eq!(diagnostic_excerpt(b"", 20, 4096), None);
        assert_eq!(diagnostic_excerpt(b"\n  \n", 20, 4096), None);
        assert_eq!(diagnostic_excerpt(b"x", 0, 4096), None);
    }

    #[test]
    fn diagnostics_init_filters_levels_and_follows_color_gate() {
        const ANSI: &str = "\x1b[";
        if let Ok(spec) = env::var("DX_OUTPUT_DIAG_CHILD") {
            let (verbose_text, mode_text) = spec.split_once(':').expect("verbose:mode");
            let verbose = verbose_text == "true";
            let mode = ColorMode::parse(mode_text).expect("mode");
            init_diagnostics_with_color(verbose, mode);
            init_diagnostics(!verbose);
            tracing::debug!("dx-probe-debug");
            tracing::info!("dx-probe-info");
            tracing::warn!("dx-probe-warn");
            tracing::error!("dx-probe-error");
            return;
        }
        let run = |spec: &str, envs: &[(&str, &str)]| -> String {
            let mut cmd = Command::new(env::current_exe().expect("test binary"));
            let _unused3 = cmd.args([INIT_TEST_PATH, "--exact"]);
            for key in ["NO_COLOR", "CLICOLOR", "CLICOLOR_FORCE", "RUST_LOG"] {
                let _unused4 = cmd.env_remove(key);
            }
            let _unused5 = cmd.env("DX_OUTPUT_DIAG_CHILD", spec);
            for &(key, value) in envs {
                let _unused6 = cmd.env(key, value);
            }
            let output = cmd.output().expect("spawn diagnostics child");
            let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
            let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
            assert!(
                output.status.success(),
                "child {spec} failed: {stderr}{stdout}"
            );
            assert!(
                stderr.contains("dx-probe-warn"),
                "child {spec} did not run the probe: {stderr}"
            );
            stderr
        };

        let quiet = run("false:never", &[]);
        assert!(quiet.contains("dx-probe-error"), "{quiet}");
        assert!(!quiet.contains("dx-probe-info"), "{quiet}");
        assert!(!quiet.contains("dx-probe-debug"), "{quiet}");
        assert!(!quiet.contains(ANSI), "{quiet}");

        let verbose = run("true:never", &[]);
        assert!(verbose.contains("dx-probe-info"), "{verbose}");
        assert!(!verbose.contains("dx-probe-debug"), "{verbose}");
        assert!(!verbose.contains("dx diagnostics initialised"), "{verbose}");

        let always = run("false:always", &[("NO_COLOR", "1")]);
        assert!(always.contains(ANSI), "{always}");

        let forced = run("false:auto", &[("CLICOLOR_FORCE", "1")]);
        assert!(forced.contains(ANSI), "{forced}");

        let forced_no_color = run("false:auto", &[("CLICOLOR_FORCE", "1"), ("NO_COLOR", "1")]);
        assert!(!forced_no_color.contains(ANSI), "{forced_no_color}");

        let piped = run("false:auto", &[]);
        assert!(!piped.contains(ANSI), "{piped}");
    }

    #[test]
    fn diagnostics_color_gate_is_tty_and_no_color_aware() {
        assert!(!colors_allowed(true, true), "NO_COLOR always wins");
        assert!(!colors_allowed(true, false), "NO_COLOR always wins");
        assert!(!colors_allowed(false, false), "no TTY means plain");
        assert!(
            colors_allowed(false, true),
            "TTY without NO_COLOR allows color"
        );
    }

    #[test]
    fn diagnostics_color_gate_honors_no_color_and_tty() {
        let prior_override = color_override();
        assert!(
            !colors_allowed_for(ColorMode::Auto, true, true),
            "a non-empty NO_COLOR must disable color"
        );
        assert!(
            colors_allowed_for(ColorMode::Auto, false, true),
            "an absent NO_COLOR on a tty allows color"
        );
        assert!(
            !colors_allowed_for(ColorMode::Auto, false, false),
            "no tty means no color"
        );
        set_color_override(ColorMode::Never);
        assert!(!color_enabled(), "never mode ignores env and tty");
        set_color_override(ColorMode::Always);
        assert!(color_enabled(), "always mode ignores env and tty");
        set_color_override(prior_override);
        assert_eq!(color_override(), prior_override);
    }

    #[test]
    fn a_piped_stdout_is_no_terminal() {
        if env::var_os("DX_OUTPUT_PIPED_CHILD").is_some() {
            assert!(!stdout_is_terminal(), "the parent pipes this stdout");
            return;
        }
        let child = Command::new(env::current_exe().expect("test binary"))
            .args([
                "diagnostics::tests::a_piped_stdout_is_no_terminal",
                "--exact",
            ])
            .env("DX_OUTPUT_PIPED_CHILD", "1")
            .output()
            .expect("spawn piped child");
        let out = String::from_utf8_lossy(&child.stdout);
        let err = String::from_utf8_lossy(&child.stderr);
        assert!(child.status.success(), "child failed: {out}{err}");
        assert!(out.contains("1 passed"), "child ran the test: {out}");
    }

    #[expect(
        unsafe_code,
        reason = "set_var and remove_var have no safe form in edition 2024"
    )]
    #[test]
    fn no_color_env_lookup_sees_empty_values() {
        if let Some(raw) = env::var_os("DX_OUTPUT_NO_COLOR_CHILD") {
            let text = raw.to_string_lossy().into_owned();
            let (_, sentinel) = text.split_once(':').expect("mode:path");
            // SAFETY: this child runs only this test, so no other thread reads the environment.
            unsafe {
                env::set_var("NO_COLOR", "");
            }
            assert!(!no_color_present(), "an empty NO_COLOR is ignored");
            // SAFETY: this child runs only this test, so no other thread reads the environment.
            unsafe {
                env::set_var("NO_COLOR", "1");
            }
            assert!(no_color_present(), "a non-empty NO_COLOR counts");
            // SAFETY: this child runs only this test, so no other thread reads the environment.
            unsafe {
                env::remove_var("NO_COLOR");
            }
            assert!(!no_color_present(), "removing NO_COLOR restores absence");
            fs::write(sentinel, b"ok").expect("sentinel");
            return;
        }
        let sentinel = env::temp_dir().join(format!("dx-output-no-color-{}", process::id()));
        discard(&sentinel);
        let before = env::var_os("NO_COLOR");
        let spawn = |mode: &str| {
            Command::new(env::current_exe().expect("test binary"))
                .args([
                    "diagnostics::tests::no_color_env_lookup_sees_empty_values",
                    "--exact",
                ])
                .env(
                    "DX_OUTPUT_NO_COLOR_CHILD",
                    format!("{mode}:{}", sentinel.display()),
                )
                .output()
                .expect("spawn env child")
        };
        let ok = spawn("empty");
        let ok_out = String::from_utf8_lossy(&ok.stdout).into_owned();
        let ok_err = String::from_utf8_lossy(&ok.stderr).into_owned();
        assert!(ok.status.success(), "child failed: {ok_out}{ok_err}");
        assert!(sentinel.exists(), "child ran the assertions: {ok_out}");
        assert_eq!(
            env::var_os("NO_COLOR"),
            before,
            "child NO_COLOR mutation dies with the child"
        );
        discard(&sentinel);
    }

    #[test]
    fn diagnostics_color_mode_parses_known_spellings() {
        assert_eq!(ColorMode::parse("auto").expect("auto"), ColorMode::Auto);
        assert_eq!(
            ColorMode::parse("always").expect("always"),
            ColorMode::Always
        );
        assert_eq!(ColorMode::parse("never").expect("never"), ColorMode::Never);
        let _error1 = ColorMode::parse("AUTO").expect_err("expected an error");
        let _error2 = ColorMode::parse("yes").expect_err("expected an error");
        assert_eq!(ColorMode::Auto.as_str(), "auto");
        assert_eq!(ColorMode::Always.as_str(), "always");
        assert_eq!(ColorMode::Never.as_str(), "never");
        assert_eq!(ColorMode::default(), ColorMode::Auto);
    }

    #[test]
    fn diagnostics_color_gates_follow_explicit_mode() {
        assert!(colors_allowed_for(ColorMode::Always, true, false));
        assert!(colors_allowed_for(ColorMode::Always, false, false));
        assert!(!colors_allowed_for(ColorMode::Never, false, true));
        assert!(!colors_allowed_for(ColorMode::Never, true, true));
        assert!(!colors_allowed_for(ColorMode::Auto, true, true));
        assert!(!colors_allowed_for(ColorMode::Auto, false, false));
        assert!(colors_allowed_for(ColorMode::Auto, false, true));
        assert!(color_enabled_for(ColorMode::Always));
        assert!(!color_enabled_for(ColorMode::Never));
    }
}
