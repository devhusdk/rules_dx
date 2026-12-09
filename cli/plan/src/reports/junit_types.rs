#[derive(Debug, Clone, PartialEq)]
pub struct JunitCase {
    pub attempt: u32,
    pub classname: Option<String>,
    pub configuration: Option<String>,
    pub error: Option<JunitMessage>,
    pub failure: Option<JunitMessage>,
    pub file: Option<String>,
    pub line: Option<u64>,
    pub name: String,
    pub run: u32,
    pub shard: u32,
    pub skipped: Option<JunitMessage>,
    pub system_err: Option<String>,
    pub system_out: Option<String>,
    pub time: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JunitMessage {
    pub message: Option<String>,
    pub text: String,
}
