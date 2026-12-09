use saphyr_parser::{Event, Parser};

/// Rule id for a template that is not valid YAML or JSON.
pub const RULE_SYNTAX: &str = "dx/cloudformation-syntax";
/// Rule id for a document that is not a template cfn-lint can read.
pub const RULE_ROOT: &str = "dx/cloudformation-root";
/// Rule id for an unusable cfn-lint config.
pub const RULE_CONFIG: &str = "dx/cloudformation-config";

/// Largest template size, in bytes, that cfn-lint is asked to read.
pub const MAX_TEMPLATE_BYTES: usize = 2 * 1024 * 1024;

const ALLOWED_CONFIG_KEYS: &[&str] = &[
    "regions",
    "ignore_checks",
    "include_checks",
    "mandatory_checks",
    "configure_rules",
    "include_experimental",
];

/// One finding the stack template preflight reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// One-based column of the finding.
    pub column: u64,
    /// One-based line of the finding.
    pub line: u64,
    /// What is wrong, in one sentence.
    pub message: String,
    /// Rule id the finding belongs to.
    pub rule: &'static str,
}

#[derive(Debug, Default)]
struct Scanned {
    aws_resource: bool,
    metadata_keys: Vec<(String, u64, u64)>,
    root_alias: Option<(u64, u64)>,
    root_is_map: bool,
    root_keys: Vec<String>,
}

enum Frame {
    Map {
        expecting_key: bool,
        key: Option<String>,
    },
    Seq,
}

fn syntax(line: usize, col: usize, detail: &str) -> Problem {
    Problem {
        column: col as u64 + 1,
        line: line.max(1) as u64,
        message: format!("not valid YAML or JSON: {detail}"),
        rule: RULE_SYNTAX,
    }
}

fn root_problem(message: &str) -> Problem {
    Problem {
        column: 1,
        line: 1,
        message: message.to_owned(),
        rule: RULE_ROOT,
    }
}

fn value_done(stack: &mut [Frame]) {
    if let Some(last) = stack.last_mut()
        && let Frame::Map {
            ref mut expecting_key,
            ..
        } = *last
    {
        *expecting_key = true;
    }
}

fn scan_scalar(out: &mut Scanned, stack: &mut [Frame], value: &str, start: saphyr_parser::Marker) {
    let expecting = matches!(
        stack.last(),
        Some(Frame::Map {
            expecting_key: true,
            ..
        })
    );
    if expecting {
        if stack.len() == 1 {
            out.root_keys.push(value.to_owned());
        }
        let merge_on_path =
            value == "<<" && (1..=3).contains(&stack.len()) && path_matches(stack, stack.len() - 1);
        if merge_on_path || (stack.len() == 4 && in_metadata_config(stack)) {
            out.metadata_keys.push((
                value.to_owned(),
                start.line().max(1) as u64,
                start.col() as u64 + 1,
            ));
        }
        if let Some(last) = stack.last_mut()
            && let Frame::Map {
                ref mut expecting_key,
                ref mut key,
            } = *last
        {
            *expecting_key = false;
            *key = Some(value.to_owned());
        }
    } else {
        if stack.len() == 3 && value.starts_with("AWS::") && is_resource_type(stack) {
            out.aws_resource = true;
        }
        value_done(stack);
    }
}

fn scan_alias(
    out: &mut Scanned,
    stack: &mut [Frame],
    start: saphyr_parser::Marker,
) -> Result<(), Problem> {
    if matches!(
        stack.last(),
        Some(Frame::Map {
            expecting_key: true,
            ..
        })
    ) {
        return Err(syntax(
            start.line(),
            start.col(),
            "an alias used as a mapping key",
        ));
    }
    let at = (start.line().max(1) as u64, start.col() as u64 + 1);
    if stack.len() == 1 {
        out.root_alias = Some(at);
    }
    if (1..=4).contains(&stack.len()) && path_matches(stack, stack.len().min(3)) {
        out.metadata_keys.push(("*alias".to_owned(), at.0, at.1));
    }
    value_done(stack);
    Ok(())
}

fn scan_yaml(text: &str) -> Result<Scanned, Problem> {
    let mut out = Scanned::default();
    let mut stack: Vec<Frame> = Vec::new();
    let mut documents = 0usize;
    for item in Parser::new_from_str(text) {
        let (event, span) =
            item.map_err(|err| syntax(err.marker().line(), err.marker().col(), err.info()))?;
        match event {
            Event::DocumentStart(_) => {
                documents += 1;
                if documents > 1 {
                    return Err(syntax(
                        span.start.line(),
                        span.start.col(),
                        "more than one document in the stream",
                    ));
                }
            }
            Event::Scalar(value, ..) => scan_scalar(&mut out, &mut stack, &value, span.start),
            Event::Alias(_) => scan_alias(&mut out, &mut stack, span.start)?,
            Event::MappingStart(..) | Event::SequenceStart(..) => {
                if matches!(
                    stack.last(),
                    Some(Frame::Map {
                        expecting_key: true,
                        ..
                    })
                ) {
                    return Err(syntax(
                        span.start.line(),
                        span.start.col(),
                        "a mapping or sequence used as a key",
                    ));
                }
                let is_map = matches!(event, Event::MappingStart(..));
                if stack.is_empty() {
                    out.root_is_map = is_map;
                }
                stack.push(if is_map {
                    Frame::Map {
                        expecting_key: true,
                        key: None,
                    }
                } else {
                    Frame::Seq
                });
            }
            Event::MappingEnd | Event::SequenceEnd => {
                let _unused = stack.pop();
                value_done(&mut stack);
            }
            Event::Nothing | Event::StreamStart | Event::StreamEnd | Event::DocumentEnd => {}
        }
    }
    Ok(out)
}

fn path_matches(stack: &[Frame], n: usize) -> bool {
    let names = ["Metadata", "cfn-lint", "config"];
    n <= names.len()
        && stack.get(..n).is_some_and(|open| {
            names.iter().zip(open).all(
                |(name, frame)| matches!(frame, Frame::Map { key: Some(key), .. } if key == name),
            )
        })
}

fn in_metadata_config(stack: &[Frame]) -> bool {
    let names = ["Metadata", "cfn-lint", "config"];
    stack.len() >= 3
        && names
            .iter()
            .zip(stack)
            .all(|(name, frame)| matches!(frame, Frame::Map { key: Some(key), .. } if key == name))
}

fn is_resource_type(stack: &[Frame]) -> bool {
    let key_of = |frame: &Frame| match *frame {
        Frame::Map { ref key, .. } => key.clone(),
        Frame::Seq => None,
    };
    matches!(
        stack,
        [first, Frame::Map { .. }, third @ Frame::Map { .. }]
            if key_of(first).as_deref() == Some("Resources")
                && key_of(third).as_deref() == Some("Type")
    )
}

fn scan_json(text: &str) -> Result<Scanned, Problem> {
    let value: serde_json::Value = serde_json::from_str(text)
        .map_err(|err| syntax(err.line(), err.column().saturating_sub(1), &err.to_string()))?;
    let mut out = Scanned::default();
    if let serde_json::Value::Object(ref root) = value {
        out.root_is_map = true;
        out.root_keys = root.keys().cloned().collect();
        if let Some(resources) = root.get("Resources").and_then(serde_json::Value::as_object) {
            out.aws_resource = resources.values().any(|resource| {
                resource
                    .get("Type")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|kind| kind.starts_with("AWS::"))
            });
        }
    }
    if let Some(config) = value
        .pointer("/Metadata/cfn-lint/config")
        .and_then(serde_json::Value::as_object)
    {
        out.metadata_keys = config.keys().map(|key| (key.clone(), 1, 1)).collect();
    } else if value.pointer("/Metadata/cfn-lint/config").is_some() {
        out.metadata_keys.push(("*non-mapping".to_owned(), 1, 1));
    }
    Ok(out)
}

fn has_extension(path: &str, extension: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .is_some_and(|ext| ext == extension)
}

fn is_json(path: &str, text: &str) -> bool {
    has_extension(path, "json")
        || (has_extension(path, "template") && text.trim_start().starts_with('{'))
}

fn decode(bytes: &[u8]) -> Result<&str, Problem> {
    if bytes.len() > MAX_TEMPLATE_BYTES {
        return Err(syntax(
            1,
            0,
            &format!("the file is larger than {MAX_TEMPLATE_BYTES} bytes"),
        ));
    }
    let text = core::str::from_utf8(bytes)
        .map_err(|error| syntax(1, 0, &format!("the file is not UTF-8: {error}")))?;
    Ok(text.strip_prefix('\u{feff}').unwrap_or(text))
}

/// Reports why the file at `path` is not a usable template, or `None` when it is.
#[must_use]
pub fn check_template(path: &str, bytes: &[u8]) -> Option<Problem> {
    if path.contains(['*', '?', '[']) {
        return Some(Problem {
            column: 1,
            line: 1,
            message: format!("the path `{path}` has a glob character that cfn-lint would expand"),
            rule: RULE_CONFIG,
        });
    }
    let text = match decode(bytes) {
        Ok(text) => text,
        Err(problem) => return Some(problem),
    };
    let scanned = if is_json(path, text) {
        scan_json(text)
    } else {
        scan_yaml(text)
    };
    let scanned = match scanned {
        Ok(scanned) => scanned,
        Err(problem) => return Some(problem),
    };
    if !scanned.root_is_map {
        return Some(root_problem(
            "a CloudFormation template needs a mapping at the root",
        ));
    }
    if let Some(found) = scanned
        .metadata_keys
        .iter()
        .find(|entry| !ALLOWED_CONFIG_KEYS.contains(&entry.0.as_str()))
    {
        let (key, line, column) = (&found.0, &found.1, &found.2);
        return Some(Problem {
            column: *column,
            line: *line,
            message: format!(
                "Metadata cfn-lint config key `{key}` is not allowed: it can load code, read other files or hide failures"
            ),
            rule: RULE_CONFIG,
        });
    }
    if scanned
        .root_keys
        .iter()
        .any(|key| key == "AWSTemplateFormatVersion")
        || scanned.aws_resource
    {
        return None;
    }
    Some(root_problem(
        "not a CloudFormation template: it needs a root AWSTemplateFormatVersion or a Resources entry with an AWS:: Type",
    ))
}

/// Rejects a cfn-lint config that is not a YAML mapping.
pub fn check_config(text: &str) -> Result<(), String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let scanned = scan_yaml(text)
        .map_err(|problem| format!("cfn_lint config line {}: {}", problem.line, problem.message))?;
    if !text.trim().is_empty() && !scanned.root_is_map {
        return Err("cfn_lint config must be a YAML mapping".to_owned());
    }
    if scanned.root_alias.is_some() {
        return Err("cfn_lint config must not use YAML aliases".to_owned());
    }
    for key in &scanned.root_keys {
        if !ALLOWED_CONFIG_KEYS.contains(&key.as_str()) {
            return Err(format!(
                "cfn_lint config key `{key}` is not allowed: dx accepts only {}",
                ALLOWED_CONFIG_KEYS.join(", ")
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "AWSTemplateFormatVersion: '2010-09-09'\n";

    fn rule(path: &str, text: &str) -> Option<&'static str> {
        check_template(path, text.as_bytes()).map(|problem| problem.rule)
    }

    #[test]
    fn forbidden_metadata_keys_are_refused() {
        for key in [
            "append_rules",
            "custom_rules",
            "override_spec",
            "parameter_files",
            "ignore_bad_template",
        ] {
            let text = format!("{BASE}Metadata:\n  cfn-lint:\n    config:\n      {key}: [x]\n");
            let problem = check_template("t.yaml", text.as_bytes()).expect(key);
            assert_eq!((problem.rule, problem.line), (RULE_CONFIG, 5), "{key}");
        }
        let json = r#"{"AWSTemplateFormatVersion":"1","Metadata":{"cfn-lint":{"config":{"custom_rules":"x"}}}}"#;
        assert_eq!(rule("t.json", json), Some(RULE_CONFIG));
    }

    #[test]
    fn metadata_alias_and_flow_forms_are_refused() {
        let alias =
            format!("{BASE}X: &a {{custom_rules: x}}\nMetadata:\n  cfn-lint:\n    config: *a\n");
        assert_eq!(rule("t.yaml", &alias), Some(RULE_CONFIG));
        let flow = format!("{BASE}Metadata: {{cfn-lint: {{config: {{override_spec: x}}}}}}\n");
        assert_eq!(rule("t.yaml", &flow), Some(RULE_CONFIG));
    }

    #[test]
    fn allowed_metadata_keys_pass() {
        let text = format!(
            "{BASE}Metadata:\n  cfn-lint:\n    config:\n      ignore_checks: [W2001]\n      regions: [us-east-1]\n"
        );
        assert_eq!(rule("t.yaml", &text), None);
    }

    #[test]
    fn glob_paths_are_refused() {
        assert_eq!(rule("a[1].yaml", BASE), Some(RULE_CONFIG));
        assert_eq!(rule("a*.yaml", BASE), Some(RULE_CONFIG));
    }

    #[test]
    fn yaml_with_short_tags_passes() {
        let text = "AWSTemplateFormatVersion: '2010-09-09'\nResources:\n  B:\n    Type: AWS::S3::Bucket\n    Properties:\n      BucketName: !Sub \"${AWS::StackName}-b\"\n      Tags: [!Ref X]\n";
        assert_eq!(rule("t.yaml", text), None);
    }

    #[test]
    fn resources_only_json_passes() {
        let text = r#"{"Resources":{"B":{"Type":"AWS::S3::Bucket"}}}"#;
        assert_eq!(rule("t.json", text), None);
    }

    #[test]
    fn json_with_bom_passes() {
        let text = "\u{feff}{\"AWSTemplateFormatVersion\":\"2010-09-09\"}";
        assert_eq!(rule("t.json", text), None);
    }

    #[test]
    fn sam_template_passes() {
        let text = "Transform: AWS::Serverless-2016-10-31\nResources:\n  F:\n    Type: AWS::Serverless::Function\n";
        assert_eq!(rule("t.yml", text), None);
    }

    #[test]
    fn template_extension_reads_json_or_yaml() {
        let json = r#"{"Resources":{"B":{"Type":"AWS::S3::Bucket"}}}"#;
        assert_eq!(rule("t.template", json), None);
        assert_eq!(
            rule(
                "t.template",
                "Resources:\n  B:\n    Type: AWS::S3::Bucket\n"
            ),
            None
        );
    }

    #[test]
    fn version_with_custom_types_passes() {
        let text =
            "AWSTemplateFormatVersion: '2010-09-09'\nResources:\n  C:\n    Type: Custom::Thing\n";
        assert_eq!(rule("t.yaml", text), None);
    }

    #[test]
    fn kubernetes_manifest_is_not_a_template() {
        let text = "apiVersion: v1\nkind: Pod\nmetadata:\n  name: x\n";
        assert_eq!(rule("k.yaml", text), Some(RULE_ROOT));
    }

    #[test]
    fn plain_json_is_not_a_template() {
        assert_eq!(rule("p.json", r#"{"name":"x"}"#), Some(RULE_ROOT));
    }

    #[test]
    fn custom_only_resources_without_version_fail() {
        let text = "Resources:\n  C:\n    Type: Custom::Thing\n";
        assert_eq!(rule("t.yaml", text), Some(RULE_ROOT));
    }

    #[test]
    fn deeper_aws_type_does_not_count() {
        let text = "Resources:\n  C:\n    Properties:\n      Type: AWS::S3::Bucket\n";
        assert_eq!(rule("t.yaml", text), Some(RULE_ROOT));
        let nested = "Other:\n  Resources:\n    B:\n      Type: AWS::S3::Bucket\n";
        assert_eq!(rule("t.yaml", nested), Some(RULE_ROOT));
    }

    #[test]
    fn non_mapping_root_fails() {
        assert_eq!(rule("t.yaml", "- a\n- b\n"), Some(RULE_ROOT));
        assert_eq!(rule("t.yaml", ""), Some(RULE_ROOT));
        assert_eq!(rule("t.json", "[1]"), Some(RULE_ROOT));
    }

    #[test]
    fn syntax_errors_are_located() {
        let problem = check_template("t.yaml", b"Resources: [\n").expect("problem");
        assert_eq!(problem.rule, RULE_SYNTAX);
        let json_problem = check_template("t.json", b"{\n  \"a\": }").expect("problem");
        assert_eq!(json_problem.rule, RULE_SYNTAX);
        assert_eq!(json_problem.line, 2);
    }

    #[test]
    fn multiple_documents_fail() {
        assert_eq!(rule("t.yaml", "A: 1\n---\nB: 2\n"), Some(RULE_SYNTAX));
    }

    #[test]
    fn invalid_utf8_and_oversize_fail() {
        let problem = check_template("t.yaml", &[0xff, 0xfe, 0x00]).expect("problem");
        assert_eq!(problem.rule, RULE_SYNTAX);
        let big = vec![b'a'; MAX_TEMPLATE_BYTES + 1];
        let oversize_problem = check_template("t.yaml", &big).expect("problem");
        assert_eq!(oversize_problem.rule, RULE_SYNTAX);
    }

    #[test]
    fn config_accepts_every_allowed_key() {
        for key in ALLOWED_CONFIG_KEYS {
            assert!(check_config(&format!("{key}: [x]\n")).is_ok(), "{key}");
        }
    }

    #[test]
    fn config_accepts_regions_and_ignore_checks() {
        check_config("regions: [us-east-1]\nignore_checks: [W2001]\n").unwrap();
        check_config("").unwrap();
    }

    #[test]
    fn config_rejects_each_unlisted_key() {
        for key in [
            "templates",
            "ignore_templates",
            "append_rules",
            "custom_rules",
            "override_spec",
            "update_specs",
            "output_file",
            "non_zero_exit_code",
            "ignore_bad_template",
            "format",
            "merge_configs",
            "deployment_files",
            "parameter_files",
            "registry_schemas",
            "debug",
        ] {
            let err = check_config(&format!("{key}: [x]\n")).expect_err(key);
            assert!(err.contains(key), "{err}");
        }
    }

    #[test]
    fn config_rejects_merge_keys_and_aliases() {
        assert!(check_config("<<: {custom_rules: x}\n").is_err());
        assert!(check_config("x_: &a [us-east-1]\nregions: *a\n").is_err());
    }

    #[test]
    fn metadata_alias_at_upper_levels_is_refused() {
        let cfn =
            format!("{BASE}X: &a {{config: {{custom_rules: x}}}}\nMetadata:\n  cfn-lint: *a\n");
        assert_eq!(rule("t.yaml", &cfn), Some(RULE_CONFIG));
        let meta =
            format!("{BASE}X: &a {{cfn-lint: {{config: {{custom_rules: x}}}}}}\nMetadata: *a\n");
        assert_eq!(rule("t.yaml", &meta), Some(RULE_CONFIG));
    }

    #[test]
    fn metadata_merge_keys_are_refused() {
        let at_meta =
            format!("{BASE}Metadata:\n  <<: {{cfn-lint: {{config: {{override_spec: x}}}}}}\n");
        assert_eq!(rule("t.yaml", &at_meta), Some(RULE_CONFIG));
        let at_lint =
            format!("{BASE}Metadata:\n  cfn-lint:\n    <<: {{config: {{override_spec: x}}}}\n");
        assert_eq!(rule("t.yaml", &at_lint), Some(RULE_CONFIG));
        let at_root = format!("{BASE}X: &a {{Metadata: {{}}}}\n<<: *a\n");
        assert_eq!(rule("t.yaml", &at_root), Some(RULE_CONFIG));
    }

    #[test]
    fn unrelated_aliases_pass() {
        let text = format!("{BASE}X: &a [1]\nY: *a\nMetadata:\n  Other: *a\n");
        assert_eq!(rule("t.yaml", &text), None);
    }

    #[test]
    fn config_ignores_nested_forbidden_names() {
        check_config("configure_rules:\n  templates: x\n").unwrap();
    }

    #[test]
    fn config_rejects_alias_as_key() {
        let err = check_config("regions: &k output_file\n*k : include_checks\n").unwrap_err();
        assert!(err.contains("alias"), "{err}");
    }

    #[test]
    fn config_rejects_non_mapping_and_bad_yaml() {
        assert!(check_config("- a\n").is_err());
        assert!(check_config("a: [\n").is_err());
    }
}
