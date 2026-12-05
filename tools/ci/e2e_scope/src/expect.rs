//! Judges the output of a consumer e2e workspace that is expected to fail or to warn.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

/// What a nested Bazel run must do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Expectation {
    /// The run fails and its output contains the text.
    Fails,
    /// The run succeeds and its output contains the text exactly once.
    WarnsOnce,
}

impl Expectation {
    /// Parses the mode word of the command line.
    ///
    /// # Errors
    ///
    /// Returns a message when the word names no expectation.
    #[inline]
    pub fn parse(word: &str) -> Result<Self, String> {
        match word {
            "fails" => Ok(Self::Fails),
            "warns-once" => Ok(Self::WarnsOnce),
            other => Err(format!("unknown mode `{other}`; use fails or warns-once")),
        }
    }
}

/// Checks the exit status and combined output of a nested run.
///
/// # Errors
///
/// Returns a message naming the first expectation the run did not meet.
#[inline]
pub fn judge(
    expectation: Expectation,
    succeeded: bool,
    needle: &str,
    output: &str,
) -> Result<(), String> {
    let count = output.matches(needle).count();
    match expectation {
        Expectation::Fails if succeeded => Err("the run succeeded but must fail".to_owned()),
        Expectation::Fails if count == 0 => Err(format!("the failure never says `{needle}`")),
        Expectation::WarnsOnce if !succeeded => Err("the run failed but must succeed".to_owned()),
        Expectation::WarnsOnce if count != 1 => {
            Err(format!("`{needle}` appears {count} times; expected once"))
        }
        Expectation::Fails | Expectation::WarnsOnce => Ok(()),
    }
}
