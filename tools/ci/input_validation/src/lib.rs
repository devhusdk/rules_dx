//! Validates the consumer workflow inputs and renders the job outputs the matrix reads.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::collections::BTreeMap;

/// The `PLATFORMS_ENV` constant.
pub const PLATFORMS_ENV: &str = "DX_PLATFORMS";
/// The `DEPLOYABLES_ENV` constant.
pub const DEPLOYABLES_ENV: &str = "DX_DEPLOYABLES";
/// The `INVOCATION_ENV` constant.
pub const INVOCATION_ENV: &str = "DX_INVOCATION_ID";
/// The `FUZZ_TIME_ENV` constant.
pub const FUZZ_TIME_ENV: &str = "DX_FUZZ_TIME";
/// The `BENCH_MAX_REGRESSION_ENV` constant.
pub const BENCH_MAX_REGRESSION_ENV: &str = "DX_BENCH_MAX_REGRESSION";

/// One `platform runner` line per CI host. Every workflow and this crate read it, so a host is added in one place.
pub const HOSTS_TXT: &str = include_str!("../hosts.txt");

/// Every CI host platform with its GitHub-hosted runner label, in `hosts.txt` order.
#[must_use]
#[inline]
pub fn hosts() -> Vec<(&'static str, &'static str)> {
    HOSTS_TXT
        .lines()
        .filter_map(|line| line.split_once(' '))
        .collect()
}

/// The `DEFAULT_PLATFORM` constant.
pub const DEFAULT_PLATFORM: &str = "linux_x86_64";

/// The `MatrixCheck` struct.
pub struct MatrixCheck {
    /// The `args` field.
    pub args: &'static [&'static str],
    /// The `id` field.
    pub id: &'static str,
    /// The `passthrough` field.
    pub passthrough: bool,
    /// The `reports` field.
    pub reports: &'static [&'static str],
    /// The `timeout` field.
    pub timeout: u32,
}

/// `check` runs generate, format, lint and typecheck in one dx invocation, so
/// they share one Bazel analysis; its timeout is the four checks it replaced.
pub const MATRIX_CHECKS: [MatrixCheck; 4] = [
    MatrixCheck {
        args: &["check"],
        id: "check",
        passthrough: true,
        reports: &["sarif=check.sarif"],
        timeout: 120,
    },
    MatrixCheck {
        args: &["license"],
        id: "license-audit",
        passthrough: false,
        reports: &[],
        timeout: 30,
    },
    MatrixCheck {
        args: &["test", "--timings"],
        id: "test",
        passthrough: true,
        reports: &[
            "junit=junit.xml",
            "failures=failures.json",
            "results=results.json",
        ],
        timeout: 60,
    },
    MatrixCheck {
        args: &["build", "--timings"],
        id: "build",
        passthrough: true,
        reports: &["failures=failures.json"],
        timeout: 60,
    },
];

const COVERAGE_TIMEOUT: u32 = 120;
const MAX_TIMEOUT: u32 = 360;

fn check_line(check: &MatrixCheck) -> String {
    format!(
        "{}|{}|{}|{}",
        check.id,
        check.args.join(" "),
        check.reports.join(" "),
        check.passthrough
    )
}

/// The `Validated` struct.
pub struct Validated {
    /// The `outputs` field.
    pub outputs: BTreeMap<String, String>,
    /// The `summary` field.
    pub summary: Vec<String>,
}

fn accepted(values: &[&str]) -> String {
    values.join(", ")
}

fn platform_names() -> Vec<&'static str> {
    hosts().into_iter().map(|(name, _)| name).collect()
}

fn platform_hint() -> String {
    format!(
        "Accepted: {}. Omit it to run {DEFAULT_PLATFORM}.",
        accepted(&platform_names())
    )
}

enum Json {
    Array(Vec<Self>),
    Bool,
    Null,
    Number,
    Object,
    Str(String),
}

impl Json {
    const fn type_name(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool => "boolean",
            Self::Number => "number",
            Self::Str(_) => "string",
            Self::Array(_) => "array",
            Self::Object => "object",
        }
    }
}

struct Parser<'life_a> {
    at: usize,
    bytes: &'life_a [u8],
}

impl Parser<'_> {
    fn array(&mut self) -> Result<Json, String> {
        self.eat(b'[')?;
        let mut items = Vec::new();
        self.blanks();
        if self.bytes.get(self.at) == Some(&b']') {
            self.at += 1;
            return Ok(Json::Array(items));
        }
        loop {
            items.push(self.value()?);
            self.blanks();
            match self.bytes.get(self.at).copied() {
                Some(b',') => self.at += 1,
                Some(b']') => {
                    self.at += 1;
                    return Ok(Json::Array(items));
                }
                None | Some(_) => return self.fail("expected ',' or ']'"),
            }
        }
    }

    fn blanks(&mut self) {
        while matches!(
            self.bytes.get(self.at).copied(),
            Some(b' ' | b'\t' | b'\n' | b'\r')
        ) {
            self.at += 1;
        }
    }

    fn eat(&mut self, byte: u8) -> Result<(), String> {
        if self.bytes.get(self.at) == Some(&byte) {
            self.at += 1;
            Ok(())
        } else {
            self.fail(&format!("expected '{}'", char::from(byte)))
        }
    }

    fn fail<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("{what} at position {}", self.at))
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.at;
        while matches!(
            self.bytes.get(self.at).copied(),
            Some(b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
        ) {
            self.at += 1;
        }
        let text = self
            .bytes
            .get(start..self.at)
            .map(|digits| String::from_utf8_lossy(digits).into_owned());
        if text.is_some_and(|text| text.parse::<f64>().is_ok()) {
            Ok(Json::Number)
        } else {
            self.fail("invalid number")
        }
    }

    fn object(&mut self) -> Result<Json, String> {
        self.eat(b'{')?;
        self.blanks();
        if self.bytes.get(self.at) == Some(&b'}') {
            self.at += 1;
            return Ok(Json::Object);
        }
        loop {
            self.blanks();
            let _unused1 = self.string()?;
            self.blanks();
            self.eat(b':')?;
            let _unused2 = self.value()?;
            self.blanks();
            match self.bytes.get(self.at).copied() {
                Some(b',') => self.at += 1,
                Some(b'}') => {
                    self.at += 1;
                    return Ok(Json::Object);
                }
                None | Some(_) => return self.fail("expected ',' or '}'"),
            }
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.eat(b'"')?;
        let mut out = Vec::new();
        loop {
            let Some(&byte) = self.bytes.get(self.at) else {
                return self.fail("unterminated string");
            };
            self.at += 1;
            match byte {
                b'"' => return Ok(String::from_utf8_lossy(&out).into_owned()),
                b'\\' => {
                    let Some(&escape) = self.bytes.get(self.at) else {
                        return self.fail("unterminated string");
                    };
                    self.at += 1;
                    match escape {
                        b'"' | b'\\' | b'/' => out.push(escape),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'u' => {
                            let hex = self.bytes.get(self.at..self.at + 4).unwrap_or_default();
                            let parsed = core::str::from_utf8(hex)
                                .ok()
                                .and_then(|text| u32::from_str_radix(text, 16).ok());
                            let Some(code) = parsed else {
                                return self.fail("invalid unicode escape");
                            };
                            self.at += 4;
                            let ch = char::from_u32(code).unwrap_or('\u{fffd}');
                            let mut buffer = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut buffer).as_bytes());
                        }
                        _ => return self.fail("invalid escape"),
                    }
                }
                0..=31 => return self.fail("invalid control character"),
                _ => out.push(byte),
            }
        }
    }

    fn value(&mut self) -> Result<Json, String> {
        self.blanks();
        match self.bytes.get(self.at).copied() {
            None => self.fail("unexpected end of input"),
            Some(b'[') => self.array(),
            Some(b'{') => self.object(),
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b't') => self.word("true", Json::Bool),
            Some(b'f') => self.word("false", Json::Bool),
            Some(b'n') => self.word("null", Json::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(_) => self.fail("unexpected character"),
        }
    }

    fn word(&mut self, word: &str, value: Json) -> Result<Json, String> {
        if self
            .bytes
            .get(self.at..)
            .is_some_and(|rest| rest.starts_with(word.as_bytes()))
        {
            self.at += word.len();
            Ok(value)
        } else {
            self.fail("unexpected value")
        }
    }
}

fn parse_json(text: &str) -> Result<Json, String> {
    let mut parser = Parser {
        at: 0,
        bytes: text.as_bytes(),
    };
    let value = parser.value()?;
    parser.blanks();
    if parser.at != parser.bytes.len() {
        return parser.fail("extra data");
    }
    Ok(value)
}

/// The `validate_platforms` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn validate_platforms(text: &str) -> Result<Vec<String>, String> {
    let hint = platform_hint();
    if text.is_empty() {
        return Ok(vec![DEFAULT_PLATFORM.to_owned()]);
    }
    let parsed = parse_json(text)
        .map_err(|error| format!("{PLATFORMS_ENV} is not a JSON array: {error}. {hint}"))?;
    let Json::Array(items) = parsed else {
        return Err(format!(
            "{PLATFORMS_ENV} is a JSON {}, not an array. {hint}",
            parsed.type_name()
        ));
    };
    if items.is_empty() {
        return Err(format!("{PLATFORMS_ENV} is an empty array. {hint}"));
    }
    let mut labels = Vec::new();
    for item in items {
        match item {
            Json::Str(label) => labels.push(label),
            other @ (Json::Null | Json::Bool | Json::Number | Json::Array(_) | Json::Object) => {
                return Err(format!(
                    "{PLATFORMS_ENV} holds a JSON {}, not a platform label string. {hint}",
                    other.type_name()
                ));
            }
        }
    }
    let names = platform_names();
    for label in &labels {
        if !names.contains(&label.as_str()) {
            return Err(format!(
                "{PLATFORMS_ENV} names unknown platform '{label}'. Accepted: {}.",
                accepted(&names)
            ));
        }
    }
    for (index, label) in labels.iter().enumerate() {
        if labels.iter().take(index).any(|earlier| earlier == label) {
            return Err(format!(
                "{PLATFORMS_ENV} lists '{label}' twice. List every platform once."
            ));
        }
    }
    Ok(labels)
}

/// The `validate_deployables` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn validate_deployables(text: &str) -> Result<Vec<String>, String> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let hint = "Pass a JSON array of labels such as [\"//pkg:npm\"], or leave it empty to publish every deployment tagged release.";
    let parsed = parse_json(text)
        .map_err(|error| format!("{DEPLOYABLES_ENV} is not a JSON array: {error}. {hint}"))?;
    let Json::Array(items) = parsed else {
        return Err(format!(
            "{DEPLOYABLES_ENV} is a JSON {}, not an array. {hint}",
            parsed.type_name()
        ));
    };
    if items.is_empty() {
        return Err(format!("{DEPLOYABLES_ENV} is an empty array. {hint}"));
    }
    let mut labels: Vec<String> = Vec::new();
    for item in items {
        let Json::Str(label) = item else {
            return Err(format!(
                "{DEPLOYABLES_ENV} holds a JSON {}, not a label string. {hint}",
                item.type_name()
            ));
        };
        let (repo, rest) = match label.find("//") {
            Some(at) => label.split_at(at),
            None => ("", label.as_str()),
        };
        let repo_ok = repo.is_empty()
            || repo
                .strip_prefix('@')
                .map(|name| name.trim_start_matches('@'))
                .is_some_and(|name| {
                    name.chars()
                        .all(|c| c.is_ascii_alphanumeric() || "_.~+-".contains(c))
                });
        let target_ok = rest
            .strip_prefix("//")
            .and_then(|reader| reader.split_once(':'))
            .is_some_and(|(package, name)| {
                !name.is_empty()
                    && package
                        .chars()
                        .chain(name.chars())
                        .all(|c| c.is_ascii_alphanumeric() || "_./+-".contains(c))
            });
        if !repo_ok || !target_ok {
            return Err(format!(
                "{DEPLOYABLES_ENV} holds '{label}', which is not a Bazel label like //pkg:name. {hint}"
            ));
        }
        if labels.contains(&label) {
            return Err(format!(
                "{DEPLOYABLES_ENV} lists '{label}' twice. List every deployable once."
            ));
        }
        labels.push(label);
    }
    Ok(labels)
}

/// The `validate_percent` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn validate_percent(text: &str, name: &str, omitted: &str) -> Result<String, String> {
    if text.is_empty() {
        return Ok(String::new());
    }
    let whole = text.bytes().all(|byte| byte.is_ascii_digit());
    if !whole || text.parse::<u32>().map_or(true, |value| value > 100) {
        return Err(format!(
            "{name}='{text}' is not a whole percent from 0 to 100. \
             Write a whole number such as 80, or omit it to {omitted}."
        ));
    }
    Ok(text.to_owned())
}

/// The `validate_fuzz_time` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn validate_fuzz_time(text: &str) -> Result<(), String> {
    let digits = text.strip_suffix(['s', 'm', 'h']).unwrap_or(text);
    let valid = !digits.is_empty()
        && digits.len() <= 6
        && digits.bytes().all(|byte| byte.is_ascii_digit())
        && digits.bytes().any(|byte| byte != b'0');
    if !text.is_empty() && !valid {
        return Err(format!(
            "{FUZZ_TIME_ENV}='{text}' is not a duration such as 90s, 5m or 1h. \
             Omit it for 300s."
        ));
    }
    Ok(())
}

/// The `validate_invocation` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn validate_invocation(text: &str) -> Result<String, String> {
    let valid = (1_usize..=40_usize).contains(&text.len())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    if !text.is_empty() && !valid {
        return Err(format!(
            "{INVOCATION_ENV}='{text}' is not 1 to 40 letters, digits, underscores \
             or hyphens. Give every call in one parent run its own ID, or omit it \
             for a single call."
        ));
    }
    Ok(text.to_owned())
}

fn quoted_list(items: &[&str]) -> String {
    let quoted: Vec<String> = items.iter().map(|item| format!("\"{item}\"")).collect();
    format!("[{}]", quoted.join(","))
}

fn render_check(check: &MatrixCheck) -> String {
    format!(
        "{{\"id\":\"{}\",\"args\":{},\"reports\":{},\"passthrough\":{},\"timeout\":{}}}",
        check.id,
        quoted_list(check.args),
        quoted_list(check.reports),
        check.passthrough,
        check.timeout
    )
}

const fn or_none(text: &str) -> &str {
    if text.is_empty() { "(none)" } else { text }
}

/// The `validate` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn validate<F: Fn(&str) -> String>(get: F) -> Result<Validated, Vec<String>> {
    let platforms = validate_platforms(&get(PLATFORMS_ENV));
    let invocation = validate_invocation(&get(INVOCATION_ENV));
    let fuzz_time = validate_fuzz_time(&get(FUZZ_TIME_ENV));
    let bench = validate_percent(
        &get(BENCH_MAX_REGRESSION_ENV),
        BENCH_MAX_REGRESSION_ENV,
        "use 20",
    );
    let (Ok(platform_labels), Ok(invocation_id), Ok(()), Ok(bench_max)) = (
        platforms.as_ref(),
        invocation.as_ref(),
        fuzz_time.clone(),
        bench.as_ref(),
    ) else {
        let errors = [
            platforms.err(),
            invocation.err(),
            fuzz_time.err(),
            bench.err(),
        ];
        return Err(errors.into_iter().flatten().collect());
    };
    let runners: Vec<String> = hosts()
        .into_iter()
        .map(|(name, runner)| format!("\"{name}\":\"{runner}\""))
        .collect();
    let platform_list: Vec<&str> = platform_labels.iter().map(String::as_str).collect();
    let timeout: u32 =
        MATRIX_CHECKS.iter().map(|check| check.timeout).sum::<u32>() + COVERAGE_TIMEOUT;
    let check_lines = MATRIX_CHECKS
        .iter()
        .map(check_line)
        .collect::<Vec<_>>()
        .join("\n");
    let suffix = if invocation_id.is_empty() {
        String::new()
    } else {
        format!("-{invocation_id}")
    };
    let mut outputs = BTreeMap::new();
    let platform_json = quoted_list(&platform_list);
    let _unused3 = outputs.insert("platforms".to_owned(), platform_json.clone());
    let _unused4 = outputs.insert("runners".to_owned(), format!("{{{}}}", runners.join(",")));
    let _unused5 = outputs.insert(
        "checks".to_owned(),
        format!(
            "[{}]",
            MATRIX_CHECKS
                .iter()
                .map(render_check)
                .collect::<Vec<_>>()
                .join(",")
        ),
    );
    let _unused6 = outputs.insert("check_lines".to_owned(), check_lines);
    let _unused7 = outputs.insert(
        "checks_timeout".to_owned(),
        timeout.min(MAX_TIMEOUT).to_string(),
    );
    let _unused8 = outputs.insert("artifact_suffix".to_owned(), suffix);
    let ids: Vec<&str> = MATRIX_CHECKS.iter().map(|check| check.id).collect();
    let summary = vec![
        format!("{PLATFORMS_ENV} {platform_json}"),
        format!("checks {}", ids.join(",")),
        format!("{INVOCATION_ENV} {}", or_none(invocation_id)),
        format!("{BENCH_MAX_REGRESSION_ENV} {}", or_none(bench_max)),
    ];
    Ok(Validated { outputs, summary })
}
