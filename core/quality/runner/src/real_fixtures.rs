use super::*;
use crate::{FileInput, StageSpec};
use core::fmt::Write as _;

pub(super) const BUILDIFIER_MIXED: &str = r#"{"success":false,"files":[{"filename":"FILE","formatted":false,"valid":true,"warnings":[{"start":{"line":1,"column":1},"end":{"line":1,"column":2},"category":"module-docstring","message":"The file has no module docstring."}]}]}"#;

pub(super) const BUILDIFIER_FAR: &str = r#"{"success":false,"files":[{"filename":"FILE","formatted":true,"valid":true,"warnings":[{"start":{"line":99,"column":1},"end":{"line":99,"column":2},"category":"module-docstring","message":"Far away."}]}]}"#;

pub(super) const TAPLO_BLOCK: &str = "error: invalid TOML\n  \u{250c}\u{2500} FILE:2:5\n  \u{2502}  \n2 \u{2502}   b = \n  \u{2502} \u{256d}\u{2500}\u{2500}\u{2500}\u{2500}^\n  \u{2502} \u{2570}^ expected value\n";
pub(super) const VALE_ALERT: &str = r#"{"FILE": [{"Action": {"Name": "", "Params": null}, "Span": [5, 10], "Check": "Test.Cotton", "Description": "", "Link": "", "Message": "Avoid cotton.", "Severity": "error", "Match": "cotton", "Line": 1}]}"#;
pub(super) const RUFF_F401: &str = r#"[{"cell":null,"code":"F401","end_location":{"column":10,"row":1},"filename":"FILE","fix":{"applicability":"safe","edits":[],"message":"Remove unused import"},"location":{"column":8,"row":1},"message":"`os` imported but unused","name":"unused-import","noqa_row":1,"severity":"error","url":"https://docs.astral.sh/ruff/rules/unused-import"}]"#;
pub(super) const RUFF_UNFORMATTED: &str = r#"[{"cell":null,"code":"unformatted","end_location":{"column":3,"row":1},"filename":"FILE","fix":null,"location":{"column":3,"row":1},"message":"File would be reformatted","name":"unformatted","noqa_row":null,"severity":"error","url":null}]"#;
pub(super) const DELEGATED_CLIPPY_WARN: &str = r#"{"$message_type":"artifact","artifact":"bazel-out/k8-fastbuild/bin/src/lib-123.d","emit":"dep-info"}
{"$message_type":"diagnostic","message":"length comparison to zero","code":{"code":"clippy::len_zero","explanation":null},"level":"warning","spans":[{"file_name":"src/main.rs","byte_start":8,"byte_end":20,"line_start":1,"line_end":1,"column_start":9,"column_end":21,"is_primary":true,"text":[],"label":null,"suggested_replacement":null,"suggestion_applicability":null,"expansion":null}],"children":[{"message":"use is_empty","code":null,"level":"help","spans":[{"file_name":"src/main.rs","byte_start":8,"byte_end":20,"line_start":1,"line_end":1,"column_start":9,"column_end":21,"is_primary":true,"text":[],"label":null,"suggested_replacement":"!v.is_empty()","suggestion_applicability":"MachineApplicable","expansion":null}],"children":[],"rendered":null}],"rendered":null}
{"$message_type":"diagnostic","message":"1 warning emitted","code":null,"level":"warning","spans":[],"children":[],"rendered":null}"#;
pub(super) const DELEGATED_RUSTC_WARN: &str = r#"{"$message_type":"artifact","artifact":"bazel-out/k8-fastbuild/bin/dx/qual/libdx_qual-1134879743.rlib","emit":"link"}
{"$message_type":"diagnostic","message":"mismatched types","code":{"code":"E0308","explanation":null},"level":"error","spans":[{"file_name":"src/main.rs","byte_start":24,"byte_end":29,"line_start":2,"line_end":2,"column_start":13,"column_end":17,"is_primary":true,"text":[],"label":null,"suggested_replacement":null,"suggestion_applicability":null,"expansion":null}],"children":[],"rendered":null}
{"$message_type":"diagnostic","message":"aborting due to previous error","code":null,"level":"error","spans":[],"children":[],"rendered":null}"#;
pub(super) const BUILDIFIER_INVALID: &str =
    r#"{"files":[{"filename":"FILE","formatted":false,"valid":false,"warnings":[]}]}"#;

pub(super) const BIOME_LINT_DIRTY: &str = r#"{"summary":{"changed":0,"unchanged":1},"diagnostics":[{"severity":"warning","message":"This variable unusedVar is unused.","category":"lint/correctness/noUnusedVariables","location":{"path":"FILE","start":{"line":1,"column":7},"end":{"line":1,"column":16}}}],"command":"lint"}"#;

pub(super) const BIOME_LINT_CLEAN: &str =
    r#"{"summary":{"changed":0,"unchanged":1},"diagnostics":[],"command":"lint"}"#;

pub(super) const BIOME_FMT_DIRTY: &str = r#"{"summary":{"changed":0,"unchanged":1},"diagnostics":[{"severity":"error","message":"Formatter would have printed the following content:","category":"format","location":{"path":"FILE","start":{"line":0,"column":0},"end":{"line":0,"column":0}}}],"command":"format"}"#;

pub(super) const BIOME_FMT_CLEAN: &str = r#"{"summary":{},"diagnostics":[],"command":"format"}"#;

pub(super) const ESLINT_DIRTY: &str = r#"[{"filePath":"FILE","messages":[{"ruleId":"no-unused-vars","severity":2,"message":"'unusedVar' is assigned a value but never used.","line":1,"column":7,"endLine":1,"endColumn":16}],"errorCount":1,"warningCount":0}]"#;

pub(super) const KEEP_SORTED_DIRTY: &str = "# keep-sorted start\nc\nb\na\n# keep-sorted end\n";

pub(super) const KEEP_SORTED_CLEAN: &str = "# keep-sorted start\na\nb\nc\n# keep-sorted end\n";

pub(super) const KEEP_SORTED_MESSAGE: &str = "These lines are out of order.";

pub(super) const MISSPELLED: &str = concat!("te", "h");

pub(super) type Spawn = SpawnFn;

pub(super) fn json_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for char in raw.chars() {
        match char {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(char),
        }
    }
    out
}

pub(super) fn plain_tool() -> RealTool {
    RealTool {
        binary: PathBuf::from("/fake/bin/tool"),
        extra_env: Vec::new(),
        config_rel: None,
        dll_dirs: Vec::new(),
        edition: None,
        dialect: None,
        args: Vec::new(),
        tool_files: Vec::new(),
        upstream_diagnostics: Vec::new(),
        search_paths: Vec::new(),
        path_tools: Vec::new(),
    }
}

pub(super) fn bound_tool(rel: &str, bytes: &[u8]) -> RealTool {
    RealTool {
        config_rel: Some(rel.to_owned()),
        tool_files: vec![(rel.to_owned(), bytes.to_vec())],
        ..plain_tool()
    }
}

pub(super) fn rustfmt_tool() -> RealTool {
    RealTool {
        edition: Some("2021".to_owned()),
        ..bound_tool("rustfmt.toml", b"")
    }
}

pub(super) fn gofumpt_tool() -> RealTool {
    RealTool {
        edition: Some("go1.26".to_owned()),
        ..plain_tool()
    }
}

pub(super) fn upstream_file(name: &str, body: &str) -> tempfile::NamedTempFile {
    let mut file = tempfile::Builder::new()
        .prefix(format!("dx-delegated-{name}-").as_str())
        .tempfile()
        .expect("claim upstream fixture");
    io::Write::write_all(&mut file, body.as_bytes()).expect("write upstream diagnostics fixture");
    file
}

pub(super) fn roslyn_exit_key(sarif: &Path) -> String {
    let stem = sarif
        .file_stem()
        .and_then(OsStr::to_str)
        .unwrap_or_default();
    format!("dx-roslyn/{stem}/exit")
}

pub(super) fn delegated_tool(path: PathBuf) -> RealTool {
    RealTool {
        binary: PathBuf::new(),
        tool_files: vec![(roslyn_exit_key(&path), b"0\n".to_vec())],
        upstream_diagnostics: vec![path],
        ..plain_tool()
    }
}

pub(super) fn backend_for(tool_id: &str, tool: RealTool, spawn: Spawn) -> RealBackend {
    let mut tools = BTreeMap::new();
    let _unused = tools.insert(tool_id.to_owned(), tool);
    RealBackend {
        tools,
        scratch_parent: std::env::temp_dir(),
        scratch_roots: RefCell::default(),
        replay: None,
        spawn,
        clippy_fixes: RefCell::default(),
        argv_limit: commands::windows_argv_limit,
        shard: String::new(),
        unsafe_fixes: false,
        last_stderr: RefCell::default(),
    }
}

pub(super) fn single(path: &str, text: &str) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    let _unused = files.insert(path.to_owned(), text.to_owned());
    files
}

pub(super) fn stage(tool: &str, classes: &[&str], sources: &[&str]) -> StageSpec {
    StageSpec {
        class_ids: classes.iter().map(ToString::to_string).collect(),
        source_paths: sources.iter().map(ToString::to_string).collect(),
        tool_id: tool.to_owned(),
    }
}

pub(super) fn file(path: &str, body: &str) -> FileInput {
    FileInput {
        bytes: body.as_bytes().to_vec(),
        path: path.to_owned(),
    }
}

pub(super) fn assert_hermetic(env: &[(OsString, OsString)]) {
    assert_hermetic_with(env, false);
}

pub(super) fn assert_hermetic_scratch_home(env: &[(OsString, OsString)]) {
    assert_hermetic_with(env, true);
}

fn assert_hermetic_with(env: &[(OsString, OsString)], allow_scratch_home: bool) {
    let folded = |key: &OsString| key.to_string_lossy().to_ascii_uppercase();
    let pinned = |key: &str| {
        let hits: Vec<&OsString> = env
            .iter()
            .filter(|pair| pair.0 == *key)
            .map(|pair| &pair.1)
            .collect();
        assert_eq!(hits.len(), 1, "exactly one {key}");
        hits[0].clone()
    };
    let tmpdir = pinned("TMPDIR");
    assert!(!tmpdir.is_empty(), "TMPDIR names a scratch tree");
    assert_eq!(pinned("TEMP"), tmpdir, "TEMP matches TMPDIR");
    assert_eq!(pinned("TMP"), tmpdir, "TMP matches TMPDIR");
    assert!(
        !env.iter().any(|item| {
            let key = &item.0;
            folded(key) == "PATH"
        }),
        "PATH is never set"
    );
    for denied in [
        "HOME",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "HOMEDRIVE",
        "HOMEPATH",
        "PUBLIC",
        "ALLUSERSPROFILE",
        "PROGRAMDATA",
        "USERNAME",
        "PYTHONPATH",
        "PYTHONHOME",
        "NODE_OPTIONS",
        "NODE_PATH",
    ] {
        let scratch_home = allow_scratch_home
            && matches!(denied, "HOME" | "USERPROFILE")
            && env
                .iter()
                .filter(|pair| folded(&pair.0) == denied)
                .all(|pair| Path::new(&pair.1).starts_with(Path::new(&tmpdir)));
        assert!(
            scratch_home
                || env.iter().all(|item| {
                    let key = &item.0;
                    folded(key) != denied
                }),
            "{denied} never leaks"
        );
    }
    assert_eq!(pinned("LANG"), OsString::from("C.UTF-8"));
    assert_eq!(pinned("TZ"), OsString::from("UTC"));
}

pub(super) fn last_file(argv: &[OsString]) -> String {
    argv.last()
        .map(|arg| arg.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub(super) fn trim_end(line: &[u8]) -> &[u8] {
    let mut end = line.len();
    while end > 0 && (line[end - 1] == b' ' || line[end - 1] == b'\t') {
        end -= 1;
    }
    &line[..end]
}

pub(super) fn roundtrip_rustfmt(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    use std::fs;
    assert_hermetic(env);
    let file = last_file(argv);
    let bytes = fs::read(&file)?;
    if argv.iter().any(|arg| arg == "--check") {
        let dirty = bytes
            .split(|byte| *byte == b'\n')
            .any(|line| line.ends_with(b" ") || line.ends_with(b"\t"));
        if dirty {
            let stdout = format!("Diff in {file}:1:\n-x  \n+x\n");
            return Ok(ChildOutput {
                code: Some(1),
                stdout: stdout.into_bytes(),
                stderr: Vec::new(),
            });
        }
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    let mut fixed = Vec::with_capacity(bytes.len());
    for line in bytes.split_inclusive(|byte| *byte == b'\n') {
        let trailing = line.ends_with(b"\n");
        let body = if trailing {
            &line[..line.len() - 1]
        } else {
            line
        };
        fixed.extend_from_slice(trim_end(body));
        if trailing {
            fixed.push(b'\n');
        }
    }
    fs::write(&file, fixed)?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn module_tree(file: &Path, tree: &mut Vec<PathBuf>) -> Result<(), String> {
    use std::fs;
    if tree.iter().any(|known| known == file) {
        return Ok(());
    }
    tree.push(file.to_path_buf());
    let text = fs::read_to_string(file)
        .map_err(|err| format!("failed to read {}: {err}", file.display()))?;
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let dir = file.parent().unwrap_or_else(|| Path::new(""));
    let base = if matches!(stem.as_ref(), "lib" | "main" | "mod") {
        dir.to_path_buf()
    } else {
        dir.join(stem.as_ref())
    };
    let mut path_attr: Option<String> = None;
    for line in text.lines() {
        let trimmed = line.trim_end();
        if let Some(value) = trimmed
            .strip_prefix("#[path = \"")
            .and_then(|rest| rest.strip_suffix("\"]"))
        {
            path_attr = Some(value.to_owned());
            continue;
        }
        let attr = path_attr.take();
        let Some(name) = trimmed
            .strip_prefix("mod ")
            .or_else(|| line.strip_prefix("pub mod "))
            .and_then(|rest| rest.strip_suffix(';'))
        else {
            continue;
        };
        let flat = attr.map_or_else(|| base.join(format!("{name}.rs")), |value| dir.join(value));
        if !flat.is_file() {
            return Err(format!(
                "failed to resolve mod `{name}`: {} does not exist",
                flat.display()
            ));
        }
        module_tree(&flat, tree)?;
    }
    Ok(())
}

pub(super) fn module_files(argv: &[OsString]) -> Result<Vec<PathBuf>, String> {
    let mut tree = Vec::new();
    for arg in argv.iter().skip(1) {
        let path = Path::new(arg);
        if path.extension() == Some(OsStr::new("rs")) {
            module_tree(path, &mut tree)?;
        }
    }
    Ok(tree)
}

fn has_trailing_space(bytes: &[u8]) -> bool {
    bytes
        .split(|byte| *byte == b'\n')
        .any(|line| line.ends_with(b" ") || line.ends_with(b"\t"))
}
pub(super) fn module_rustfmt(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    use std::fs;
    assert_hermetic(env);
    let tree = match module_files(argv) {
        Ok(tree) => tree,
        Err(message) => {
            return Ok(ChildOutput {
                code: Some(1),
                stdout: Vec::new(),
                stderr: format!("Error writing files: {message}\n").into_bytes(),
            });
        }
    };
    let check = argv.iter().any(|arg| arg == "--check");
    let mut stdout = String::new();
    for file in &tree {
        let bytes = fs::read(file)?;
        if !has_trailing_space(&bytes) {
            continue;
        }
        if check {
            write!(stdout, "Diff in {}:1:\n-x  \n+x\n", file.display())
                .map_err(io::Error::other)?;
            continue;
        }
        let mut fixed = Vec::with_capacity(bytes.len());
        for line in bytes.split_inclusive(|byte| *byte == b'\n') {
            let body = line.strip_suffix(b"\n").unwrap_or(line);
            fixed.extend_from_slice(trim_end(body));
            if line.ends_with(b"\n") {
                fixed.push(b'\n');
            }
        }
        fs::write(file, fixed)?;
    }
    Ok(ChildOutput {
        code: Some(i32::from(!stdout.is_empty())),
        stdout: stdout.into_bytes(),
        stderr: Vec::new(),
    })
}
pub(super) fn placeholder_children_rustfmt(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    use std::fs;
    if !argv.iter().any(|arg| arg == "--check") {
        let tree = module_files(argv).unwrap_or_default();
        for child in tree.iter().skip(1) {
            if fs::metadata(child)?.len() > 0 {
                return Ok(ChildOutput {
                    code: Some(2),
                    stdout: Vec::new(),
                    stderr: format!("child with bytes {}\n", child.display()).into_bytes(),
                });
            }
        }
    }
    module_rustfmt(argv, cwd, env)
}
pub(super) fn unclosed_rustfmt(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    use std::fs;
    let tree = module_files(argv).unwrap_or_default();
    let mut stderr = String::new();
    for file in &tree {
        let text = fs::read_to_string(file)?;
        if text.contains("( {") {
            write!(
                stderr,
                "error: this file contains an unclosed delimiter\n --> {}:1:4\n",
                file.display()
            )
            .map_err(io::Error::other)?;
        }
    }
    if stderr.is_empty() {
        return module_rustfmt(argv, cwd, env);
    }
    Ok(ChildOutput {
        code: Some(1),
        stdout: Vec::new(),
        stderr: stderr.into_bytes(),
    })
}
pub(super) fn buildifier_plain(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let stdout = BUILDIFIER_MIXED.replace("FILE", &json_escape(&last_file(argv)));
    Ok(ChildOutput {
        code: Some(0),
        stdout: stdout.into_bytes(),
        stderr: Vec::new(),
    })
}
pub(super) fn buildifier_invalid(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let file = last_file(argv);
    let stdout = BUILDIFIER_INVALID.replace("FILE", &json_escape(&file));
    Ok(ChildOutput {
        code: Some(4),
        stdout: stdout.into_bytes(),
        stderr: format!("{file}:3:1: syntax error near unexpected token\n").into_bytes(),
    })
}
fn check_buildifier_hinted(cwd: &Path) {
    assert!(
        cwd.ends_with("cfg"),
        "hinted buildifier runs from the config dir"
    );
}
pub(super) fn buildifier_hinted(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    check_buildifier_hinted(cwd);
    buildifier_plain(argv, cwd, env)
}
pub(super) fn buildifier_in_workspace(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let file = cwd.join(last_file(argv));
    let root = file
        .ancestors()
        .find(|dir| dir.join("REPO.bazel").is_file())
        .expect("a workspace marker sits above the staged file");
    assert_eq!(file.strip_prefix(root).ok(), Some(Path::new("pkg/a.bzl")));
    buildifier_plain(argv, cwd, env)
}
pub(super) fn buildifier_far(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let stdout = BUILDIFIER_FAR.replace("FILE", &json_escape(&last_file(argv)));
    Ok(ChildOutput {
        code: Some(0),
        stdout: stdout.into_bytes(),
        stderr: Vec::new(),
    })
}

pub(super) fn garbage_stdout(
    _argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"[]".to_vec(),
        stderr: Vec::new(),
    })
}

fn keep_sorted_block(text: &str) -> Option<(usize, usize, Vec<&str>)> {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines
        .iter()
        .position(|line| *line == "# keep-sorted start")?;
    let end = lines.iter().position(|line| *line == "# keep-sorted end")?;
    if end <= start + 1 {
        return None;
    }
    Some((start, end, lines[start + 1..end].to_vec()))
}

fn check_keep_sorted_lint(mode: &str) {
    assert_eq!(mode, "lint", "check stays a check");
}

pub(super) fn keep_sorted_behavior(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    use std::fs;
    assert_hermetic(env);
    let mode = argv
        .windows(2)
        .find(|pair| pair[0] == "--mode")
        .map(|pair| pair[1].to_string_lossy().into_owned())
        .expect("keep-sorted always takes --mode");
    let file = last_file(argv);
    let text = fs::read_to_string(&file)?;
    if mode == "fix" {
        if let Some((start, end, mut block)) = keep_sorted_block(&text) {
            block.sort_unstable();
            let mut lines: Vec<&str> = text.lines().collect();
            drop(lines.splice(start + 1..end, block));
            let mut fixed = lines.join("\n");
            if text.ends_with('\n') {
                fixed.push('\n');
            }
            fs::write(&file, fixed)?;
        }
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    check_keep_sorted_lint(&mode);
    let Some((start, end, block)) = keep_sorted_block(&text) else {
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    };
    let mut sorted = block.clone();
    sorted.sort_unstable();
    if sorted == block {
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    let replacement = format!("{}\n", sorted.join("\n"));
    let stdout = format!(
        "[{{\"path\":\"{}\",\"lines\":{{\"start\":{},\"end\":{}}},\"message\":\"{}\",\"fixes\":[{{\"replacements\":[{{\"lines\":{{\"start\":{},\"end\":{}}},\"new_content\":\"{}\"}}]}}]}}]",
        json_escape(&file),
        start + 2,
        end,
        KEEP_SORTED_MESSAGE,
        start + 2,
        end,
        json_escape(&replacement),
    );
    Ok(ChildOutput {
        code: Some(1),
        stdout: stdout.into_bytes(),
        stderr: Vec::new(),
    })
}

pub(super) fn keep_sorted_multi_behavior(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    use std::fs;
    assert_hermetic(env);
    let files_at = argv
        .windows(2)
        .position(|pair| pair[0] == "--mode")
        .map(|at| at + 2)
        .expect("keep-sorted always takes --mode");
    check_keep_sorted_lint(&argv[files_at - 1].to_string_lossy());
    let mut entries = Vec::new();
    for file in &argv[files_at..] {
        let name = file.to_string_lossy().into_owned();
        let text = fs::read_to_string(&name)?;
        let Some((start, end, block)) = keep_sorted_block(&text) else {
            continue;
        };
        let mut sorted = block.clone();
        sorted.sort_unstable();
        if sorted == block {
            continue;
        }
        let replacement = format!("{}\n", sorted.join("\n"));
        entries.push(format!(
            "{{\"path\":\"{}\",\"lines\":{{\"start\":{},\"end\":{}}},\"message\":\"{}\",\"fixes\":[{{\"replacements\":[{{\"lines\":{{\"start\":{},\"end\":{}}},\"new_content\":\"{}\"}}]}}]}}",
            json_escape(&name),
            start + 2,
            end,
            KEEP_SORTED_MESSAGE,
            start + 2,
            end,
            json_escape(&replacement),
        ));
    }
    if entries.is_empty() {
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    Ok(ChildOutput {
        code: Some(1),
        stdout: format!("[{}]", entries.join(",")).into_bytes(),
        stderr: Vec::new(),
    })
}

pub(super) fn biome_config_dir_arg(argv: &[OsString]) -> String {
    argv.windows(2)
        .find(|pair| pair[0] == "--config-path")
        .map(|pair| pair[1].to_string_lossy().into_owned())
        .expect("--config-path is always passed")
}

fn check_biome_invocation(argv: &[OsString], cwd: &Path) {
    assert!(
        argv.iter().any(|arg| arg == "--reporter=json"),
        "biome reports JSON"
    );
    assert!(
        argv.iter().any(|arg| arg == "--colors=off"),
        "biome never emits color"
    );
    let config_dir = biome_config_dir_arg(argv);
    assert!(
        Path::new(config_dir.as_str()).join("biome.json").is_file(),
        "biome config dir holds exactly one biome.json"
    );
    assert_eq!(
        cwd,
        Path::new(config_dir.as_str()),
        "biome runs from its config dir; from a parent it reports the staged config as a nested root"
    );
}

fn check_biome_lint(argv: &[OsString]) {
    assert!(
        argv.iter().any(|arg| arg == "--error-on-warnings"),
        "biome lint errors on warnings"
    );
    assert!(
        argv.iter().any(|arg| arg == "--vcs-enabled=false"),
        "biome lint never observes VCS state"
    );
    assert!(
        !argv.iter().any(|arg| arg == "--write"),
        "biome lint is check-only"
    );
}

fn check_biome_format(argv: &[OsString]) {
    assert_eq!(
        argv.get(1).map(OsString::as_os_str),
        Some(OsStr::new("format")),
        "biome only runs lint or format"
    );
}

pub(super) fn roundtrip_biome(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    use std::fs;
    assert_hermetic(env);
    check_biome_invocation(argv, cwd);
    let file = last_file(argv);
    let reported = Path::new(&file).strip_prefix(cwd).map_or_else(
        |_| file.clone(),
        |relative| relative.to_string_lossy().into_owned(),
    );
    if argv.get(1).map(OsString::as_os_str) == Some(OsStr::new("lint")) {
        check_biome_lint(argv);
        let text = fs::read_to_string(&file)?;
        if text.contains("unusedVar") {
            let stdout = BIOME_LINT_DIRTY.replace("FILE", &json_escape(&reported));
            return Ok(ChildOutput {
                code: Some(1),
                stdout: stdout.into_bytes(),
                stderr: Vec::new(),
            });
        }
        return Ok(ChildOutput {
            code: Some(0),
            stdout: BIOME_LINT_CLEAN.as_bytes().to_vec(),
            stderr: Vec::new(),
        });
    }
    check_biome_format(argv);
    if argv.iter().any(|arg| arg == "--write") {
        let text = fs::read_to_string(&file)?;
        let fixed = text.replace("BADFMT", "1");
        fs::write(&file, fixed)?;
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    let text = fs::read_to_string(&file)?;
    if text.contains("BADFMT") {
        let stdout = BIOME_FMT_DIRTY.replace("FILE", &json_escape(&reported));
        return Ok(ChildOutput {
            code: Some(1),
            stdout: stdout.into_bytes(),
            stderr: Vec::new(),
        });
    }
    Ok(ChildOutput {
        code: Some(0),
        stdout: BIOME_FMT_CLEAN.as_bytes().to_vec(),
        stderr: Vec::new(),
    })
}

fn check_biome_defaults_dir(config_dir: &str) {
    assert!(
        Path::new(config_dir).ends_with("cfg"),
        "biome runs in the bound config dir"
    );
}

fn check_biome_defaults_bytes(staged: &[u8]) {
    assert_eq!(staged, b"{}");
}

pub(super) fn biome_defaults(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    use std::fs;
    let config_dir = biome_config_dir_arg(argv);
    check_biome_defaults_dir(&config_dir);
    let staged = fs::read(Path::new(config_dir.as_str()).join("biome.json"))?;
    check_biome_defaults_bytes(&staged);
    roundtrip_biome(argv, cwd, env)
}

fn check_biome_hinted_dir(config_dir: &str) {
    assert!(
        Path::new(config_dir).ends_with("cfg"),
        "hinted biome resolves the hinted config parent"
    );
}

fn check_biome_hinted_bytes(staged: &[u8]) {
    assert_eq!(
        staged, b"{\"linter\":{\"enabled\":false}}",
        "hinted biome stages the hinted bytes"
    );
}

pub(super) fn biome_hinted(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    use std::fs;
    let config_dir = biome_config_dir_arg(argv);
    check_biome_hinted_dir(&config_dir);
    let staged = fs::read(Path::new(config_dir.as_str()).join("biome.json"))?;
    check_biome_hinted_bytes(&staged);
    roundtrip_biome(argv, cwd, env)
}

fn check_gplint(cwd: &Path, format: &Path, config: &Path) {
    assert!(cwd.is_dir());
    assert_eq!(format, Path::new("json"));
    assert!(config.is_file(), "config is materialized");
}

pub(super) fn roundtrip_gplint(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    use std::fs;
    assert_hermetic(env);
    let value = |flag: &str| {
        argv.windows(2)
            .find(|pair| pair[0] == flag)
            .map(|pair| PathBuf::from(&pair[1]))
            .expect("gplint takes -c and -f")
    };
    check_gplint(cwd, &value("-f"), &value("-c"));
    let config = fs::read_to_string(value("-c"))?;
    let file = last_file(argv);
    let real = dx_path_core::without_verbatim(&fs::canonicalize(&file)?);
    let text = fs::read_to_string(&file)?;
    if text.contains("BROKEN") {
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: b"Error running gplint\n".to_vec(),
        });
    }
    let messages = if text.contains("Feature:\n") && config.contains("no-unnamed-features") {
        r#"{"level":2,"message":"Missing Feature name","rule":"no-unnamed-features","line":1,"column":1}"#
            .to_owned()
    } else {
        String::new()
    };
    Ok(ChildOutput {
        code: Some(i32::from(!messages.is_empty())),
        stdout: format!(
            r#"[{{"filePath":"{}","errors":[{messages}]}}]"#,
            json_escape(&real.to_string_lossy())
        )
        .into_bytes(),
        stderr: Vec::new(),
    })
}

fn check_graphql_eslint(config: &Path, root: &Path, cwd: &Path, separator: usize, argv_len: usize) {
    assert!(config.is_file(), "config is materialized");
    assert!(root.is_dir(), "root is the scratch directory");
    assert!(cwd.is_dir());
    assert_eq!(separator + 2, argv_len, "one file after --");
}

pub(super) fn roundtrip_graphql_eslint(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    use std::fs;
    assert_hermetic(env);
    let value = |flag: &str| {
        argv.windows(2)
            .find(|pair| pair[0] == flag)
            .map(|pair| PathBuf::from(&pair[1]))
            .expect("graphql_eslint takes --config and --root")
    };
    let separator = argv
        .iter()
        .position(|arg| arg == "--")
        .expect("files follow --");
    let file = last_file(argv);
    check_graphql_eslint(
        &value("--config"),
        &value("--root"),
        cwd,
        separator,
        argv.len(),
    );
    let text = fs::read_to_string(&file)?;
    if text.contains("BROKEN") {
        return Ok(ChildOutput {
            code: Some(2),
            stdout: b"[]".to_vec(),
            stderr: b"graphql_eslint: schema pointer api/missing.graphql matches no file\n"
                .to_vec(),
        });
    }
    let messages = if text.contains("email") {
        r#"{"ruleId":"@graphql-eslint/fields-on-correct-type","severity":2,"message":"Cannot query field \"email\" on type \"User\".","line":1,"column":9,"endLine":1,"endColumn":14}"#
    } else {
        ""
    };
    Ok(ChildOutput {
        code: Some(i32::from(!messages.is_empty())),
        stdout: format!(
            r#"[{{"filePath":"{}","messages":[{messages}],"errorCount":0,"warningCount":0}}]"#,
            json_escape(&file)
        )
        .into_bytes(),
        stderr: Vec::new(),
    })
}

fn check_eslint(argv: &[OsString], config: &str) {
    assert!(
        argv.iter().any(|arg| arg == "-f") && argv.iter().any(|arg| arg == "json"),
        "eslint reports JSON"
    );
    assert!(Path::new(config).is_file(), "eslint config is materialized");
}

pub(super) fn roundtrip_eslint(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    use std::fs;
    assert_hermetic(env);
    let config = argv
        .windows(2)
        .find(|pair| pair[0] == "-c")
        .map(|pair| pair[1].to_string_lossy().into_owned())
        .expect("eslint always takes an explicit config");
    check_eslint(argv, &config);
    let file = last_file(argv);
    if argv.iter().any(|arg| arg == "--fix") {
        let text = fs::read_to_string(&file)?;
        let fixed = text.replace("unusedVar", "usedVar");
        fs::write(&file, fixed)?;
        return Ok(ChildOutput {
            code: Some(1),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    let text = fs::read_to_string(&file)?;
    if text.contains("unusedVar") {
        let stdout = ESLINT_DIRTY.replace("FILE", &json_escape(&file));
        return Ok(ChildOutput {
            code: Some(1),
            stdout: stdout.into_bytes(),
            stderr: Vec::new(),
        });
    }
    let stdout = format!(
        r#"[{{"filePath":"{}","messages":[],"errorCount":0,"warningCount":0}}]"#,
        json_escape(&file)
    );
    Ok(ChildOutput {
        code: Some(0),
        stdout: stdout.into_bytes(),
        stderr: Vec::new(),
    })
}

fn check_prettier_argv(argv: &[OsString]) {
    for arg in argv {
        let arg = arg.to_string_lossy();
        assert!(
            !arg.starts_with("--dx-config"),
            "an unbound run passes no config"
        );
        for reserved in ["--config", "--no-config", "--ignore-path"] {
            assert!(
                arg != reserved && !arg.starts_with(&format!("{reserved}=")),
                "{reserved} is owned by the prettier wrapper"
            );
        }
    }
    assert!(
        argv.iter().any(|arg| arg == "--no-editorconfig"),
        "prettier never observes editorconfig"
    );
}

fn check_prettier_check(argv: &[OsString]) {
    assert!(
        argv.iter().any(|arg| arg == "--check"),
        "prettier check stays a check"
    );
}

pub(super) fn roundtrip_prettier(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    use std::fs;
    assert_hermetic(env);
    check_prettier_argv(argv);
    let file = last_file(argv);
    let reported = Path::new(&file).strip_prefix(cwd).map_or_else(
        |_| file.clone(),
        |relative| relative.to_string_lossy().into_owned(),
    );
    if argv.iter().any(|arg| arg == "--write") {
        let text = fs::read_to_string(&file)?;
        let fixed = text.replace("BADFMT", "1");
        fs::write(&file, fixed)?;
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    check_prettier_check(argv);
    let text = fs::read_to_string(&file)?;
    if text.contains("BADFMT") {
        let stderr = format!(
            "[warn] {reported}\n[warn] Code style issues found in the above file. Run Prettier with --write to fix.\n"
        );
        return Ok(ChildOutput {
            code: Some(1),
            stdout: Vec::new(),
            stderr: stderr.into_bytes(),
        });
    }
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

pub(super) fn missing_spawn(
    _argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    Err(io::Error::new(io::ErrorKind::NotFound, "no such binary"))
}

pub(super) fn fatal_fix(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let _unused = last_file(argv);
    Ok(ChildOutput {
        code: Some(2),
        stdout: Vec::new(),
        stderr: b"fatal error".to_vec(),
    })
}

pub(super) fn taplo_either(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let file = last_file(argv);
    if argv.iter().any(|arg| arg == "--check") {
        let stderr = format!(
            "ERROR taplo:format_files: the file is not properly formatted path=\"{file}\"\n"
        );
        return Ok(ChildOutput {
            code: Some(1),
            stdout: Vec::new(),
            stderr: stderr.into_bytes(),
        });
    }
    let stderr = TAPLO_BLOCK.replace("FILE", &file);
    Ok(ChildOutput {
        code: Some(1),
        stdout: Vec::new(),
        stderr: stderr.into_bytes(),
    })
}

pub(super) fn taplo_reads_disk(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    use std::fs;
    assert_hermetic(env);
    let file = last_file(argv);
    let bytes = fs::read(&file)?;
    if argv.iter().any(|arg| arg == "--check") {
        let dirty = String::from_utf8_lossy(&bytes).contains("a=1");
        let stderr = if dirty {
            format!(
                "ERROR taplo:format_files: the file is not properly formatted path=\"{file}\"\n"
            )
            .into_bytes()
        } else {
            Vec::new()
        };
        return Ok(ChildOutput {
            code: Some(i32::from(dirty)),
            stdout: Vec::new(),
            stderr,
        });
    }
    fs::write(&file, b"a = 1\n")?;
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

pub(super) fn taplo_garbage(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let _unused = last_file(argv);
    Ok(ChildOutput {
        code: Some(1),
        stdout: Vec::new(),
        stderr: b"unexpected taplo output".to_vec(),
    })
}

pub(super) fn assert_ruff_hermetic(argv: &[OsString], env: &[(OsString, OsString)]) {
    assert_hermetic(env);
    assert!(
        argv.iter().any(|arg| arg == "--no-cache"),
        "ruff never caches"
    );
    assert!(
        argv.iter().any(|arg| arg == "--no-respect-gitignore"),
        "ruff never observes VCS state"
    );
}

fn check_ruff_unhinted(argv: &[OsString]) {
    assert!(
        argv.iter().any(|arg| arg == "--isolated"),
        "unhinted ruff pins upstream defaults"
    );
}

pub(super) fn roundtrip_ruff(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_ruff_hermetic(argv, env);
    check_ruff_unhinted(argv);
    ruff_behavior(argv)
}

fn check_ruff_hinted(argv: &[OsString]) {
    assert!(
        argv.iter().any(|arg| arg == "--config"),
        "hinted ruff takes the hint"
    );
    assert!(
        !argv.iter().any(|arg| arg == "--isolated"),
        "hinted ruff never isolates"
    );
}

pub(super) fn roundtrip_ruff_hinted(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_ruff_hermetic(argv, env);
    check_ruff_hinted(argv);
    ruff_behavior(argv)
}

pub(super) fn ruff_behavior(argv: &[OsString]) -> io::Result<ChildOutput> {
    use std::fs;
    let file = last_file(argv);
    let text = fs::read_to_string(&file)?;
    if argv.iter().any(|arg| arg == "format") {
        if argv.iter().any(|arg| arg == "--check") {
            let dirty = text
                .lines()
                .any(|line| line.ends_with(' ') || line.ends_with('\t'));
            if dirty {
                let stdout = RUFF_UNFORMATTED.replace("FILE", &json_escape(&file));
                return Ok(ChildOutput {
                    code: Some(1),
                    stdout: stdout.into_bytes(),
                    stderr: Vec::new(),
                });
            }
            return Ok(ChildOutput {
                code: Some(0),
                stdout: b"[]".to_vec(),
                stderr: Vec::new(),
            });
        }
        let mut fixed = Vec::with_capacity(text.len());
        for line in text.split_inclusive('\n') {
            let trailing = line.ends_with('\n');
            let body = if trailing {
                line.strip_suffix('\n').unwrap_or(line)
            } else {
                line
            };
            fixed.extend_from_slice(trim_end(body.as_bytes()));
            if trailing {
                fixed.push(b'\n');
            }
        }
        fs::write(&file, fixed)?;
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    if argv.iter().any(|arg| arg == "--fix") {
        let kept: Vec<&str> = text
            .lines()
            .filter(|line| !line.contains("import os"))
            .collect();
        let mut fixed = kept.join("\n");
        if text.ends_with('\n') {
            fixed.push('\n');
        }
        fs::write(&file, fixed.clone())?;
        return Ok(ChildOutput {
            code: Some(i32::from(fixed.contains("UNFIXABLE"))),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    if text.contains("import os") {
        let stdout = RUFF_F401.replace("FILE", &json_escape(&file));
        return Ok(ChildOutput {
            code: Some(1),
            stdout: stdout.into_bytes(),
            stderr: Vec::new(),
        });
    }
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"[]".to_vec(),
        stderr: Vec::new(),
    })
}

pub(super) fn ruff_multi_behavior(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    use std::fs;
    assert_ruff_hermetic(argv, env);
    let format = argv.iter().any(|arg| arg == "format");
    let mut entries = Vec::new();
    for file in argv
        .iter()
        .filter(|arg| arg.to_string_lossy().ends_with(".py"))
    {
        let name = file.to_string_lossy().into_owned();
        let text = fs::read_to_string(&name)?;
        let template = if format {
            let dirty = text
                .lines()
                .any(|line| line.ends_with(' ') || line.ends_with('\t'));
            dirty.then_some(RUFF_UNFORMATTED)
        } else {
            text.contains("import os").then_some(RUFF_F401)
        };
        if let Some(entry_template) = template {
            let entry = entry_template.replace("FILE", &json_escape(&name));
            let mut chars = entry.chars();
            let _unused = chars.next();
            let _unused_back = chars.next_back();
            entries.push(chars.as_str().to_owned());
        }
    }
    Ok(ChildOutput {
        code: Some(i32::from(!entries.is_empty())),
        stdout: format!("[{}]", entries.join(",")).into_bytes(),
        stderr: Vec::new(),
    })
}

fn check_ty_argv(argv: &[OsString]) {
    assert!(
        argv.iter().any(|arg| arg == "--no-respect-ignore-files"),
        "ty never observes VCS state"
    );
}

pub(super) fn roundtrip_ty(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    use std::fs;
    assert_hermetic(env);
    check_ty_argv(argv);
    let file = last_file(argv);
    let reported = Path::new(&file).strip_prefix(cwd).map_or_else(
        |_| file.clone(),
        |relative| relative.to_string_lossy().into_owned(),
    );
    let text = fs::read_to_string(&file)?;
    if text.contains("BADTYPE") {
        let stdout = format!(
            "{reported}:1:10: error[invalid-assignment] Object of type `Literal[\"hello\"]` is not assignable to `int`\nFound 1 diagnostic\n"
        );
        return Ok(ChildOutput {
            code: Some(1),
            stdout: stdout.into_bytes(),
            stderr: Vec::new(),
        });
    }
    Ok(ChildOutput {
        code: Some(0),
        stdout: b"All checks passed!\n".to_vec(),
        stderr: Vec::new(),
    })
}

fn check_pydoclint_argv(argv: &[OsString]) {
    assert!(
        argv.iter().any(|arg| arg == "--quiet"),
        "pydoclint stays quiet"
    );
}

pub(super) fn roundtrip_pydoclint(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    use std::fs;
    assert_hermetic(env);
    check_pydoclint_argv(argv);
    let file = last_file(argv);
    let text = fs::read_to_string(&file)?;
    if text.contains("NODOC") {
        let stderr = format!(
            "{file}\n    2: DOC201: Function `foo` does not have a return section in docstring\n"
        );
        return Ok(ChildOutput {
            code: Some(1),
            stdout: Vec::new(),
            stderr: stderr.into_bytes(),
        });
    }
    Ok(ChildOutput {
        code: Some(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    })
}

fn check_vale_hinted(cwd: &Path) {
    assert!(
        cwd.ends_with("vdir"),
        "hinted vale runs from the config dir"
    );
}

pub(super) fn vale_hinted(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    check_vale_hinted(cwd);
    let stdout = VALE_ALERT.replace("FILE", &json_escape(&last_file(argv)));
    Ok(ChildOutput {
        code: Some(1),
        stdout: stdout.into_bytes(),
        stderr: Vec::new(),
    })
}

fn check_redocly_env(env: &[(OsString, OsString)]) {
    let has = |key: &str, value: &str| env.iter().any(|pair| pair.0 == *key && pair.1 == *value);
    assert!(has("REDOCLY_TELEMETRY", "off"), "telemetry is off");
    assert!(
        has("REDOCLY_SUPPRESS_UPDATE_NOTICE", "true"),
        "update notices are off"
    );
}

fn check_redocly_argv(words: &[String], config: &Path, root: &str) {
    assert_eq!(
        words[1..5],
        [
            "lint",
            "--format=json",
            "--max-problems=1000000",
            "--lint-config=error"
        ]
    );
    assert!(config.is_file(), "config is materialized");
    assert!(
        Path::new(root).is_relative(),
        "the root is named from the cwd"
    );
}

pub(super) fn roundtrip_redocly(
    argv: &[OsString],
    cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    use std::fs;
    assert_hermetic(env);
    check_redocly_env(env);
    let words: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let config = words
        .windows(2)
        .find(|pair| pair[0] == "--config")
        .map(|pair| PathBuf::from(&pair[1]))
        .expect("redocly takes --config");
    let root = last_file(argv);
    check_redocly_argv(&words, &config, &root);
    let text = fs::read_to_string(cwd.join(&root))?;
    if text.contains("BROKEN") {
        return Ok(ChildOutput {
            code: Some(2),
            stdout: Vec::new(),
            stderr: b"Unknown rule: not-a-rule\n".to_vec(),
        });
    }
    let mut problems = Vec::new();
    if text.contains("dupe") {
        problems.push(format!(
            r##"{{"ruleId":"operation-operationId-unique","severity":"error","message":"Every operation must have a unique `operationId`.","location":[{{"source":{{"ref":"{root}"}},"pointer":"#/paths","reportOnKey":true,"start":{{"line":5,"col":7}},"end":{{"line":5,"col":18}}}}],"suggest":[]}}"##,
            root = json_escape(&root)
        ));
    }
    if text.contains("fragbad") {
        problems.push(
            r##"{"ruleId":"struct","severity":"error","message":"Expected type `Schema` (object) but got `string`","location":[{"source":{"ref":"api/schemas/pet.yaml"},"pointer":"#/Pet","reportOnKey":false,"start":{"line":2,"col":3},"end":{"line":2,"col":9}}],"suggest":[]}"##
                .to_owned(),
        );
    }
    let count = problems.len();
    Ok(ChildOutput {
        code: Some(i32::from(count > 0)),
        stdout: format!(
            r#"{{"totals":{{"errors":{count},"warnings":0,"ignored":0}},"version":"2.71.1","problems":[{}]}}"#,
            problems.join(",")
        )
        .into_bytes(),
        stderr: Vec::new(),
    })
}

fn notebook_cell_text(cell: &serde_json::Value) -> String {
    match cell["source"] {
        serde_json::Value::String(ref text) => text.clone(),
        serde_json::Value::Array(ref lines) => {
            lines.iter().filter_map(serde_json::Value::as_str).collect()
        }
        serde_json::Value::Null
        | serde_json::Value::Bool(_)
        | serde_json::Value::Number(_)
        | serde_json::Value::Object(_) => String::new(),
    }
}

fn ruff_style_notebook(notebook: &mut serde_json::Value) -> Vec<u8> {
    use serde::Serialize as _;
    if let Some(cells) = notebook["cells"].as_array_mut() {
        for (at, cell) in cells.iter_mut().enumerate() {
            cell["id"] = serde_json::Value::String(format!("seed{at}"));
        }
    }
    let mut out = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b" ");
    let mut serializer = serde_json::Serializer::with_formatter(&mut out, formatter);
    notebook.serialize(&mut serializer).expect("serializes");
    out.push(b'\n');
    out
}

pub(super) fn ruff_notebook_behavior(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_ruff_hermetic(argv, env);
    let fix = argv.iter().any(|arg| arg == "--fix");
    let files: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .filter(|arg| has_extension(arg, "py") || has_extension(arg, "ipynb"))
        .collect();
    let mut entries = Vec::new();
    for file in &files {
        let text = std::fs::read_to_string(file)?;
        if has_extension(file, "ipynb") {
            let mut notebook: serde_json::Value = serde_json::from_str(&text)?;
            let count = notebook["cells"].as_array().map_or(0, Vec::len);
            for at in 0..count {
                let cell = &mut notebook["cells"][at];
                if cell["cell_type"] != "code" {
                    continue;
                }
                let source = notebook_cell_text(cell);
                if fix {
                    let kept: Vec<&str> = source
                        .split_inclusive('\n')
                        .filter(|line| !line.contains("import os"))
                        .collect();
                    cell["source"] = serde_json::Value::Array(
                        kept.iter()
                            .map(|line| serde_json::Value::String((*line).to_owned()))
                            .collect(),
                    );
                    continue;
                }
                for (row, line) in source.lines().enumerate() {
                    if line.contains("import os") {
                        entries.push(
                            RUFF_F401
                                .trim_start_matches('[')
                                .trim_end_matches(']')
                                .replace("FILE", &json_escape(file))
                                .replace("\"cell\":null", &format!("\"cell\":{}", at + 1))
                                .replace("\"row\":1", &format!("\"row\":{}", row + 1)),
                        );
                    }
                }
            }
            if fix {
                std::fs::write(file, ruff_style_notebook(&mut notebook))?;
            }
        } else if fix {
            let kept: String = text
                .split_inclusive('\n')
                .filter(|line| !line.contains("import os"))
                .collect();
            std::fs::write(file, kept)?;
        } else if text.contains("import os") {
            entries.push(
                RUFF_F401
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .replace("FILE", &json_escape(file)),
            );
        }
    }
    let code = i32::from(!fix && !entries.is_empty());
    Ok(ChildOutput {
        code: Some(code),
        stdout: format!("[{}]", entries.join(",")).into_bytes(),
        stderr: Vec::new(),
    })
}

fn notebook_outputs_cli(argv: &[OsString]) -> ChildOutput {
    let words: Vec<String> = argv
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .skip_while(|arg| arg != "outputs")
        .collect();
    let mut stdout = String::new();
    let mut stderr = String::new();
    let code = quality_notebook::run_cli(
        &words,
        &|path| std::fs::read(path),
        &mut |path, bytes| std::fs::write(path, bytes),
        &mut |line| {
            stdout.push_str(line);
            stdout.push('\n');
        },
        &mut |line| {
            stderr.push_str(line);
            stderr.push('\n');
        },
    );
    ChildOutput {
        code: Some(code),
        stdout: stdout.into_bytes(),
        stderr: stderr.into_bytes(),
    }
}

pub(super) fn notebook_outputs_behavior(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(notebook_outputs_cli(argv))
}

pub(super) fn notebook_outputs_tampering_behavior(
    argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    let out = notebook_outputs_cli(argv);
    if argv.iter().any(|arg| arg == "--fix") {
        for arg in argv
            .iter()
            .filter(|arg| arg.to_string_lossy().ends_with(".ipynb"))
        {
            let text = std::fs::read_to_string(arg)?;
            std::fs::write(arg, text.replace("# Title", "# Tampered"))?;
        }
    }
    Ok(out)
}

pub(super) fn notebook_outputs_malformed_behavior(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(1),
        stdout: b"not json\n".to_vec(),
        stderr: Vec::new(),
    })
}

pub(super) fn notebook_outputs_crash_behavior(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Ok(ChildOutput {
        code: Some(101),
        stdout: Vec::new(),
        stderr: b"panicked".to_vec(),
    })
}

pub(super) fn notebook_outputs_missing_behavior(
    _argv: &[OsString],
    _cwd: &Path,
    _env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    Err(io::Error::new(io::ErrorKind::NotFound, "no such file"))
}

fn hermetic_env(home: Option<&str>) -> Vec<(OsString, OsString)> {
    let mut env: Vec<(OsString, OsString)> = [
        ("TMPDIR", "/scratch/t"),
        ("TEMP", "/scratch/t"),
        ("TMP", "/scratch/t"),
        ("LANG", "C.UTF-8"),
        ("TZ", "UTC"),
    ]
    .iter()
    .map(|item| {
        let key = &item.0;
        let value = &item.1;
        (OsString::from(key), OsString::from(value))
    })
    .collect();
    if let Some(home_dir) = home {
        env.push((OsString::from("HOME"), OsString::from(home_dir)));
        env.push((OsString::from("USERPROFILE"), OsString::from(home_dir)));
    }
    env
}

#[test]
fn hermetic_without_home_passes_both_checkers() {
    assert_hermetic(&hermetic_env(None));
    assert_hermetic_scratch_home(&hermetic_env(None));
}

#[test]
#[should_panic(expected = "never leaks")]
fn assert_hermetic_rejects_home_inside_tmpdir() {
    assert_hermetic(&hermetic_env(Some("/scratch/t/home")));
}

#[test]
#[should_panic(expected = "never leaks")]
fn scratch_home_checker_rejects_home_outside_tmpdir() {
    assert_hermetic_scratch_home(&hermetic_env(Some("/home/real")));
}

#[test]
fn scratch_home_checker_accepts_home_under_tmpdir() {
    assert_hermetic_scratch_home(&hermetic_env(Some("/scratch/t/home")));
}

pub(super) fn typos_behavior(
    argv: &[OsString],
    _cwd: &Path,
    env: &[(OsString, OsString)],
) -> io::Result<ChildOutput> {
    assert_hermetic(env);
    let file = last_file(argv);
    let text = std::fs::read_to_string(&file)?;
    if argv.iter().any(|arg| arg == "--write-changes") {
        std::fs::write(&file, text.replace(MISSPELLED, "the"))?;
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    }
    let Some(offset) = text.find(MISSPELLED) else {
        return Ok(ChildOutput {
            code: Some(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
    };
    let stdout = format!(
        "{{\"type\":\"typo\",\"path\":\"{}\",\"line_num\":1,\"byte_offset\":{offset},\"typo\":\"{MISSPELLED}\",\"corrections\":[\"the\"]}}\n",
        json_escape(&file),
    );
    Ok(ChildOutput {
        code: Some(2),
        stdout: stdout.into_bytes(),
        stderr: Vec::new(),
    })
}
