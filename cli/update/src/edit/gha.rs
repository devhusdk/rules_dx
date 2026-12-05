use core::ops::Range;
use saphyr_parser::{Event, Parser, ScalarStyle};
use serde_json::Value;
use std::fs;
use std::io;
use std::path::Path;

/// Workflow dir.
pub const WORKFLOW_DIR: &str = ".github/workflows";

/// Commit json env.
pub const COMMIT_JSON_ENV: &str = "DX_BUMP_GITHUB_COMMIT_JSON";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
/// Uses kind.
pub enum UsesKind {
    /// The Job variant.
    Job,
    /// The Step variant.
    Step,
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// Uses pin.
pub struct UsesPin {
    /// The comment field.
    pub comment: Option<String>,
    /// The kind field.
    pub kind: UsesKind,
    /// The span field.
    pub span: Range<usize>,
    /// The style field.
    pub style: ScalarStyle,
    /// The value field.
    pub value: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
/// Workflow pins.
pub struct WorkflowPins {
    /// The indirect field.
    pub indirect: bool,
    /// The loose field.
    pub loose: Vec<String>,
    /// The pins field.
    pub pins: Vec<UsesPin>,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
/// Workflow yaml error.
pub enum WorkflowYamlError {
    #[error("workflow is not valid YAML: {0}")]
    /// The Parse variant.
    Parse(String),
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Role {
    Job,
    Jobs,
    Other,
    Root,
    Step,
    Steps,
}

enum Shape {
    Map { key: Option<String> },
    Seq,
}

struct Frame {
    role: Role,
    shape: Shape,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
/// Gha resolve error.
pub enum GhaResolveError {
    #[error("empty GitHub commit response (nothing widened; never invent a SHA)")]
    /// The Empty variant.
    Empty,
    #[error(
        "invalid GitHub commit response: not a JSON object (nothing widened; never invent a SHA)"
    )]
    /// The `InvalidJson` variant.
    InvalidJson,
    #[error(
        "GitHub commit response carries an invalid SHA {sha:?} (nothing widened; never invent a SHA)"
    )]
    /// The `InvalidSha` variant.
    InvalidSha {
        /// The sha field.
        sha: String,
    },
    #[error("GitHub commit response carries no commit SHA (nothing widened; never invent a SHA)")]
    /// The `MissingSha` variant.
    MissingSha,
    #[error(
        "GitHub reported {message:?} for the requested ref (nothing widened; never invent a SHA)"
    )]
    /// The Upstream variant.
    Upstream {
        /// The message field.
        message: String,
    },
}

#[must_use]
/// Workflow file.
#[inline]
pub fn workflow_file(name: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("yml") || ext.eq_ignore_ascii_case("yaml"))
}

fn child_role(parent: Option<&Frame>) -> (Role, bool, Option<String>) {
    let Some(frame) = parent else {
        return (Role::Root, false, None);
    };
    match frame.shape {
        Shape::Seq => (
            if frame.role == Role::Steps {
                Role::Step
            } else {
                Role::Other
            },
            false,
            None,
        ),
        Shape::Map { key: None } => (Role::Other, true, None),
        Shape::Map { key: Some(ref key) } => {
            let name = Some(key.as_str());
            let role = match (frame.role, name) {
                (Role::Root, Some("jobs")) => Role::Jobs,
                (Role::Jobs, _) => Role::Job,
                (Role::Job, Some("steps")) => Role::Steps,
                _ => Role::Other,
            };
            (role, false, Some(key.clone()))
        }
    }
}

fn advance(stack: &mut [Frame]) {
    if let Some(frame) = stack.last_mut()
        && let Shape::Map { ref mut key } = frame.shape
    {
        *key = match *key {
            None => Some(String::new()),
            Some(_) => None,
        };
    }
}

/// Parse workflow pins.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn parse_workflow_pins(content: &str) -> Result<WorkflowPins, WorkflowYamlError> {
    let mut offsets: Vec<usize> = content.char_indices().map(|(at, _)| at).collect();
    offsets.push(content.len());
    let byte = |index: usize| offsets.get(index).copied().unwrap_or(content.len());
    let mut stack: Vec<Frame> = Vec::new();
    let mut found = WorkflowPins {
        indirect: false,
        loose: Vec::new(),
        pins: Vec::new(),
    };
    let mut aliased = false;
    for item in Parser::new_from_str(content) {
        let (event, span) = item.map_err(|error| WorkflowYamlError::Parse(error.to_string()))?;
        match event {
            Event::DocumentStart(_) => stack.clear(),
            Event::Alias(_) => {
                let (_, is_key, key) = child_role(stack.last());
                if !is_key && key.as_deref() == Some("uses") {
                    found.indirect = true;
                }
                aliased = true;
                advance(&mut stack);
            }
            Event::Scalar(value, style, _, _) => {
                let (_, is_key, key) = child_role(stack.last());
                if is_key {
                    if value == "<<" {
                        found.indirect = true;
                    }
                    if let Some(frame) = stack.last_mut()
                        && let Shape::Map { key: ref mut slot } = frame.shape
                    {
                        *slot = Some(value.to_string());
                    }
                    continue;
                }
                if key.as_deref() == Some("uses") {
                    let parent = stack.last().map(|frame| frame.role);
                    found.loose.push(value.to_string());
                    let kind = match parent {
                        Some(Role::Job) => Some(UsesKind::Job),
                        Some(Role::Step) => Some(UsesKind::Step),
                        _ => None,
                    };
                    if let Some(known_kind) = kind {
                        let pin_span = scalar_span(
                            content,
                            byte(span.start.index()),
                            byte(span.end.index()),
                            style,
                        );
                        found.pins.push(UsesPin {
                            comment: trailing_comment(content, pin_span.end),
                            kind: known_kind,
                            span: pin_span,
                            style,
                            value: value.to_string(),
                        });
                    }
                }
                advance(&mut stack);
            }
            Event::MappingStart(..) | Event::SequenceStart(..) => {
                let (role, is_key, _) = child_role(stack.last());
                let is_map = matches!(event, Event::MappingStart(..));
                let resolved_role = match (role, is_map) {
                    (Role::Root | Role::Job | Role::Step | Role::Jobs, true)
                    | (Role::Steps, false) => role,
                    _ => Role::Other,
                };
                if is_key {
                    advance(&mut stack);
                }
                stack.push(Frame {
                    role: resolved_role,
                    shape: if is_map {
                        Shape::Map { key: None }
                    } else {
                        Shape::Seq
                    },
                });
            }
            Event::MappingEnd | Event::SequenceEnd => {
                drop(stack.pop());
                advance(&mut stack);
            }
            Event::Nothing | Event::StreamStart | Event::StreamEnd | Event::DocumentEnd => {}
        }
    }
    if aliased && found.loose.len() > found.pins.len() {
        found.indirect = true;
    }
    Ok(found)
}

fn trailing_comment(content: &str, end: usize) -> Option<String> {
    let rest = content.get(end..)?;
    let line = rest.split('\n').next()?;
    let text = line.trim_start().strip_prefix('#')?.trim();
    (!text.is_empty() && line.starts_with(char::is_whitespace)).then(|| text.to_owned())
}

#[must_use]
/// Version numbers.
#[inline]
pub fn version_numbers(version: &str) -> Option<Vec<u64>> {
    let parts: Vec<u64> = version
        .strip_prefix('v')
        .unwrap_or(version)
        .split('.')
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    (1..=3).contains(&parts.len()).then_some(parts)
}

#[must_use]
/// Replace version comment.
#[inline]
pub fn replace_version_comment(content: &str, pin: &UsesPin, tag: &str) -> Option<String> {
    let rest = content.get(pin.span.end..)?;
    let line = rest.split('\n').next()?;
    if !line.starts_with(char::is_whitespace) {
        return None;
    }
    let trimmed = line.trim_start();
    let after_hash = trimmed.strip_prefix('#')?;
    let word = after_hash.split_whitespace().next()?;
    drop(version_numbers(word)?);
    let word_at = pin
        .span
        .end
        .saturating_add(line.len().saturating_sub(trimmed.len()))
        .saturating_add(1)
        .saturating_add(after_hash.find(word)?);
    let mut out = String::with_capacity(content.len().saturating_add(tag.len()));
    out.push_str(content.get(..word_at)?);
    out.push_str(tag);
    out.push_str(content.get(word_at.saturating_add(word.len())..)?);
    Some(out)
}

/// List workflows.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn list_workflows(workspace: &Path) -> io::Result<Vec<String>> {
    let mut names: Vec<String> = fs::read_dir(workspace.join(WORKFLOW_DIR))?
        .filter_map(|entry| {
            let dir_entry = entry.ok()?;
            let name = dir_entry.file_name().into_string().ok()?;
            let is_file = fs::metadata(dir_entry.path()).is_ok_and(|meta| meta.is_file());
            (workflow_file(&name) && is_file).then(|| format!("{WORKFLOW_DIR}/{name}"))
        })
        .collect();
    names.sort();
    Ok(names)
}

fn scalar_span(content: &str, start: usize, end: usize, style: ScalarStyle) -> Range<usize> {
    let quote = match style {
        ScalarStyle::SingleQuoted => '\'',
        ScalarStyle::DoubleQuoted => '"',
        ScalarStyle::Plain | ScalarStyle::Literal | ScalarStyle::Folded => return start..end,
    };
    let Some(rest) = content.get(start..) else {
        return start..end;
    };
    let mut chars = rest.char_indices().skip(1).peekable();
    while let Some((at, ch)) = chars.next() {
        if quote == '"' && ch == '\\' {
            let _escaped = chars.next();
        } else if ch == quote {
            if quote == '\'' && matches!(chars.peek(), Some(&(_, '\''))) {
                let _doubled = chars.next();
            } else {
                return start..start.saturating_add(at).saturating_add(1);
            }
        }
    }
    start..end
}

#[must_use]
/// Split pin.
#[inline]
pub fn split_pin(value: &str) -> Option<(&str, &str)> {
    let (action, reference) = value.split_once('@')?;
    if action.is_empty() || action.chars().any(char::is_whitespace) {
        return None;
    }
    Some((action, reference))
}

#[must_use]
/// Pin targets package.
#[inline]
pub fn pin_targets_package(kind: UsesKind, value: &str, package: &str) -> bool {
    let Some((action, _)) = split_pin(value) else {
        return false;
    };
    let mut parts = action.splitn(3, '/');
    let (Some(owner), Some(repo)) = (parts.next(), parts.next()) else {
        return false;
    };
    if !format!("{owner}/{repo}").eq_ignore_ascii_case(package) {
        return false;
    }
    match (kind, parts.next()) {
        (_, None) => kind == UsesKind::Step,
        (UsesKind::Step, Some(path)) => {
            !path.is_empty() && !path.split('/').any(|part| part.is_empty() || part == "..")
        }
        (UsesKind::Job, Some(path)) => {
            path.starts_with(".github/workflows/")
                && (Path::new(path).extension().is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("yml") || ext.eq_ignore_ascii_case("yaml")
                }))
        }
    }
}

#[must_use]
/// Replace pin reference.
#[inline]
pub fn replace_pin_reference(content: &str, pin: &UsesPin, sha: &str) -> Option<String> {
    let (_, reference) = split_pin(&pin.value)?;
    if reference.is_empty() || reference.chars().any(char::is_whitespace) {
        return None;
    }
    let raw = content.get(pin.span.clone())?;
    let (open, close) = match pin.style {
        ScalarStyle::Plain => (0, 0),
        ScalarStyle::SingleQuoted | ScalarStyle::DoubleQuoted => (1, 1),
        ScalarStyle::Literal | ScalarStyle::Folded => return None,
    };
    let inner_end = raw.len().checked_sub(close)?;
    let inner = raw.get(open..inner_end)?;
    let prefix = inner.strip_suffix(reference)?;
    if !prefix.ends_with('@') {
        return None;
    }
    let tail_at = pin
        .span
        .start
        .saturating_add(open)
        .saturating_add(prefix.len());
    let mut out = String::with_capacity(content.len().saturating_add(sha.len()));
    out.push_str(content.get(..tail_at)?);
    out.push_str(sha);
    out.push_str(content.get(pin.span.start.saturating_add(inner_end)..)?);
    Some(out)
}

/// Resolve sha from commit response.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn resolve_sha_from_commit_response(text: &str) -> Result<String, GhaResolveError> {
    if text.trim().is_empty() {
        return Err(GhaResolveError::Empty);
    }
    let value: Value = serde_json::from_str(text)
        .ok()
        .ok_or(GhaResolveError::InvalidJson)?;
    let object = value.as_object().ok_or(GhaResolveError::InvalidJson)?;
    match object.get("sha").and_then(Value::as_str) {
        Some(sha) => {
            if dx_digest::is_commit_sha(sha) {
                Ok(sha.to_owned())
            } else {
                Err(GhaResolveError::InvalidSha {
                    sha: sha.to_owned(),
                })
            }
        }
        None => match object.get("message").and_then(Value::as_str) {
            Some(message) => Err(GhaResolveError::Upstream {
                message: message.to_owned(),
            }),
            None => Err(GhaResolveError::MissingSha),
        },
    }
}

#[cfg(test)]
mod comment_tests {
    use super::*;

    #[test]
    fn reads_trailing_comments_for_every_quote_style() {
        let text = "jobs:\n  a:\n    steps:\n      - uses: a/b@1 # v1\n      - uses: 'a/c@2'  #  v2 x\n      - uses: \"a/d@3\" # v3\n      - uses: a/e@4\n";
        let pins = parse_workflow_pins(text).expect("parse").pins;
        let comments: Vec<_> = pins.iter().map(|pin| pin.comment.as_deref()).collect();
        assert_eq!(comments, [Some("v1"), Some("v2 x"), Some("v3"), None]);
    }

    fn first_pin(text: &str) -> UsesPin {
        parse_workflow_pins(text).expect("parse").pins.remove(0)
    }

    #[test]
    fn rewrites_only_the_version_word_of_a_comment() {
        let cases = [
            ("- uses: a/b@1 # v4\n", Some("- uses: a/b@1 # v5\n")),
            (
                "- uses: a/b@1 # v4.1.0 note\n",
                Some("- uses: a/b@1 # v5 note\n"),
            ),
            ("- uses: 'a/b@1'  #  v4\n", Some("- uses: 'a/b@1'  #  v5\n")),
            ("- uses: \"a/b@1\" # v4", Some("- uses: \"a/b@1\" # v5")),
            ("- uses: a/b@1 # pinned\n", None),
            ("- uses: a/b@1\n", None),
        ];
        let wrap = |line: &str| format!("jobs:\n  a:\n    steps:\n      {line}");
        for (text, want) in cases {
            let text_2 = wrap(text);
            let want_2 = want.map(wrap);
            let text_3 = text_2.as_str();
            let pin = first_pin(text_3);
            assert_eq!(
                replace_version_comment(text_3, &pin, "v5").as_deref(),
                want_2.as_deref(),
                "{text_3:?}"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    #[cfg(all(unix, not(target_os = "macos")))]
    use std::ffi::OsStr;
    use std::fs;

    #[test]
    fn list_workflows_keeps_only_utf8_files() {
        use std::process;
        let root = env::temp_dir().join(format!("dx-gha-list-{}", process::id()));
        dx_atomic_fs::discard_dir(&root);
        let dir = root.join(WORKFLOW_DIR);
        fs::create_dir_all(dir.join("folder.yml")).unwrap();
        fs::write(dir.join("ci.yml"), "name: ci\n").unwrap();
        fs::write(dir.join("notes.txt"), "x").unwrap();
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use std::os::unix::ffi::OsStrExt as _;
            let odd = dir.join(OsStr::from_bytes(b"bad\xff.yml"));
            fs::write(odd, "name: odd\n").unwrap();
        }
        assert_eq!(
            list_workflows(&root).unwrap(),
            vec![".github/workflows/ci.yml".to_owned()]
        );
        fs::remove_dir_all(&root).unwrap();
    }
}
