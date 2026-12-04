/// Junit case.
#[derive(Debug, Clone, PartialEq)]
pub struct JunitCase {
    /// Name.
    pub name: String,
    /// Classname.
    pub classname: Option<String>,
    /// Time.
    pub time: f64,
    /// Failure.
    pub failure: Option<JunitMessage>,
    /// Error.
    pub error: Option<JunitMessage>,
    /// Skipped.
    pub skipped: Option<JunitMessage>,
    /// System out.
    pub system_out: Option<String>,
    /// System err.
    pub system_err: Option<String>,
    /// Shard.
    pub shard: u32,
    /// Attempt.
    pub attempt: u32,
    /// Run.
    pub run: u32,
    /// Configuration.
    pub configuration: Option<String>,
    /// File.
    pub file: Option<String>,
    /// Line.
    pub line: Option<u64>,
}

/// Junit message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JunitMessage {
    /// Message.
    pub message: Option<String>,
    /// Text.
    pub text: String,
}
