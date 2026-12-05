/// Junit case.
#[derive(Debug, Clone, PartialEq)]
pub struct JunitCase {
    /// Attempt.
    pub attempt: u32,
    /// Classname.
    pub classname: Option<String>,
    /// Configuration.
    pub configuration: Option<String>,
    /// Error.
    pub error: Option<JunitMessage>,
    /// Failure.
    pub failure: Option<JunitMessage>,
    /// File.
    pub file: Option<String>,
    /// Line.
    pub line: Option<u64>,
    /// Name.
    pub name: String,
    /// Run.
    pub run: u32,
    /// Shard.
    pub shard: u32,
    /// Skipped.
    pub skipped: Option<JunitMessage>,
    /// System err.
    pub system_err: Option<String>,
    /// System out.
    pub system_out: Option<String>,
    /// Time.
    pub time: f64,
}

/// Junit message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JunitMessage {
    /// Message.
    pub message: Option<String>,
    /// Text.
    pub text: String,
}
