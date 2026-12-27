use quality_exec_schema::scratch::Scratch;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageSpec {
    pub check_only: Vec<String>,
    pub class_ids: Vec<String>,
    pub source_paths: Vec<String>,
    pub tool_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileInput {
    pub bytes: Vec<u8>,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RunnerError {
    #[error("duplicate file {path:?}")]
    DuplicateFile { path: String },
    #[error("empty class ids at stage {stage}")]
    EmptyClassIds { stage: usize },
    #[error("empty producer: want a non-empty producer")]
    EmptyProducer,
    #[error("empty stage sources at stage {stage}")]
    EmptyStageSources { stage: usize },
    #[error("empty stages: want at least one stage")]
    EmptyStages,
    #[error("empty tool id at stage {stage}")]
    EmptyToolId { stage: usize },
    #[error("invalid UTF-8 for {path:?}: {reason}")]
    InvalidUtf8 { path: String, reason: String },
    #[error("missing file {path:?}")]
    MissingFile { path: String },
    #[error("tool execution failed for {tool_id}: {detail}")]
    ToolExecution { detail: String, tool_id: String },
    #[error("invalid tool output for {tool_id}: {detail}")]
    ToolOutput { detail: String, tool_id: String },
    #[error("unknown capability {capability:?}: want lint, typecheck, or format")]
    UnknownCapability { capability: String },
    #[error("unknown tool {tool_id:?}")]
    UnknownTool { tool_id: String },
    #[error("unplaceable finding for {tool_id}: {detail}")]
    UnplaceableFinding { detail: String, tool_id: String },
}

#[inline]
#[must_use]
pub fn execution(tool_id: &str, detail: String) -> RunnerError {
    RunnerError::ToolExecution {
        tool_id: tool_id.to_owned(),
        detail,
    }
}

#[inline]
pub fn cleaned<T>(tool_id: &str, scratch: Scratch, value: T) -> Result<T, RunnerError> {
    scratch
        .close()
        .map_err(|err| execution(tool_id, format!("scratch cleanup: {err}")))?;
    Ok(value)
}
