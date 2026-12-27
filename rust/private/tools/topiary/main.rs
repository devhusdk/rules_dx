use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::ExitCode;

use topiary_core::{Language, Operation, TopiaryQuery, formatter_str};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lang {
    Ocaml,
    OcamlInterface,
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Changed(String),
    Clean,
    Error(String),
    Syntax { line: usize, column: usize },
}

struct Args {
    files: Vec<String>,
    language: Option<Lang>,
    write: bool,
}

impl Lang {
    fn from_name(name: &str) -> Option<Self> {
        match name {
            "ocaml" => Some(Self::Ocaml),
            "ocaml_interface" => Some(Self::OcamlInterface),
            _ => None,
        }
    }

    fn from_path(path: &str) -> Option<Self> {
        match Path::new(path).extension()?.to_str()? {
            "ml" => Some(Self::Ocaml),
            "mli" => Some(Self::OcamlInterface),
            _ => None,
        }
    }

    fn grammar(self) -> tree_sitter::Language {
        match self {
            Self::Ocaml => tree_sitter_ocaml::LANGUAGE_OCAML.into(),
            Self::OcamlInterface => tree_sitter_ocaml::LANGUAGE_OCAML_INTERFACE.into(),
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Ocaml => "ocaml",
            Self::OcamlInterface => "ocaml_interface",
        }
    }

    fn query(self) -> &'static str {
        match self {
            Self::Ocaml => topiary_queries::ocaml(),
            Self::OcamlInterface => topiary_queries::ocaml_interface(),
        }
    }
}

fn stderr_line(message: &str) {
    drop(writeln!(io::stderr(), "{message}"));
}

fn stdout_line(message: &str) {
    drop(writeln!(io::stdout(), "{message}"));
}

fn first_syntax_error(lang: Lang, source: &str) -> Result<Option<(usize, usize)>, String> {
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&lang.grammar())
        .map_err(|err| format!("cannot load {} grammar: {err}", lang.name()))?;
    let tree = parser
        .parse(source, None)
        .ok_or_else(|| "parser produced no tree".to_owned())?;
    let root = tree.root_node();
    if !root.has_error() {
        return Ok(None);
    }
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.is_error() || node.is_missing() {
            let point = node.start_position();
            return Ok(Some((
                point.row.saturating_add(1),
                point.column.saturating_add(1),
            )));
        }
        if node.has_error() {
            let mut cursor = node.walk();
            let start = stack.len();
            stack.extend(node.children(&mut cursor));
            if let Some(added) = stack.get_mut(start..) {
                added.reverse();
            }
        }
    }
    Ok(Some((1, 1)))
}

fn format_source(lang: Lang, source: &str) -> Outcome {
    match first_syntax_error(lang, source) {
        Ok(Some((line, column))) => return Outcome::Syntax { line, column },
        Ok(None) => {}
        Err(message) => return Outcome::Error(message),
    }
    let grammar = lang.grammar().into();
    let formatting_query = match TopiaryQuery::new(&grammar, lang.query()) {
        Ok(query) => query,
        Err(err) => return Outcome::Error(format!("invalid formatting query: {err}")),
    };
    let language = Language {
        name: lang.name().to_owned(),
        formatting_query,
        injection_query: None,
        grammar,
        indent: None,
    };
    let operation = Operation::Format {
        skip_idempotence: false,
        tolerate_parsing_errors: false,
        skip_stage: None,
    };
    let mut output = Vec::new();
    if let Err(err) = formatter_str(source, &mut output, &language, operation, None) {
        let message = err
            .to_string()
            .lines()
            .next()
            .unwrap_or("format failed")
            .to_owned();
        return Outcome::Error(message);
    }
    match String::from_utf8(output) {
        Ok(formatted) if formatted == source => Outcome::Clean,
        Ok(formatted) => Outcome::Changed(formatted),
        Err(_) => Outcome::Error("formatter produced invalid UTF-8".to_owned()),
    }
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut parsed = Args {
        files: Vec::new(),
        language: None,
        write: false,
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--write" => parsed.write = true,
            "--language" => {
                let name = args.next().ok_or("--language needs a value")?;
                parsed.language = Some(
                    Lang::from_name(&name).ok_or_else(|| format!("unknown language `{name}`"))?,
                );
            }
            flag if flag.starts_with("--") => return Err(format!("unknown flag `{flag}`")),
            _ => parsed.files.push(arg),
        }
    }
    if parsed.files.is_empty() {
        return Err("no input files".to_owned());
    }
    Ok(parsed)
}

fn run(args: &Args) -> u8 {
    let mut changed = false;
    let mut failed = false;
    for path in &args.files {
        let Some(lang) = args.language.or_else(|| Lang::from_path(path)) else {
            stderr_line(&format!(
                "{path}: error: unsupported file extension (expected .ml or .mli)"
            ));
            failed = true;
            continue;
        };
        let source = match fs::read_to_string(path) {
            Ok(source) => source,
            Err(err) => {
                stderr_line(&format!("{path}: error: {err}"));
                failed = true;
                continue;
            }
        };
        match format_source(lang, &source) {
            Outcome::Clean => {}
            Outcome::Changed(formatted) => {
                if args.write {
                    if let Err(err) = fs::write(path, formatted) {
                        stderr_line(&format!("{path}: error: {err}"));
                        failed = true;
                    }
                } else {
                    stdout_line(path);
                    changed = true;
                }
            }
            Outcome::Syntax { line, column } => {
                stderr_line(&format!("{path}:{line}:{column}: syntax error"));
                failed = true;
            }
            Outcome::Error(message) => {
                stderr_line(&format!("{path}: error: {message}"));
                failed = true;
            }
        }
    }
    if failed { 2 } else { u8::from(changed) }
}

fn main() -> ExitCode {
    match parse_args(env::args().skip(1)) {
        Ok(args) => ExitCode::from(run(&args)),
        Err(message) => {
            stderr_line(&format!("dx_topiary: {message}"));
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn scratch_dir(name: &str) -> PathBuf {
        let dir = PathBuf::from(env::var_os("TEST_TMPDIR").unwrap()).join(name);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn clean_input_is_unchanged() {
        assert_eq!(format_source(Lang::Ocaml, "let x = 1\n"), Outcome::Clean);
    }

    #[test]
    fn dirty_input_is_reformatted() {
        match format_source(Lang::Ocaml, "let   x=1\n") {
            Outcome::Changed(out) => assert_eq!(out, "let x = 1\n"),
            other @ (Outcome::Clean | Outcome::Syntax { .. } | Outcome::Error(_)) => {
                panic!("unexpected {other:?}")
            }
        }
    }

    #[test]
    fn interface_extension_selects_interface_grammar() {
        assert_eq!(Lang::from_path("a/b.mli"), Some(Lang::OcamlInterface));
        assert_eq!(Lang::from_path("a/b.ml"), Some(Lang::Ocaml));
        assert_eq!(
            format_source(Lang::OcamlInterface, "val x : int\n"),
            Outcome::Clean
        );
    }

    #[test]
    fn a_syntax_error_names_its_line_and_column() {
        assert_eq!(
            format_source(Lang::Ocaml, "let x = 1\nlet = = 2\n"),
            Outcome::Syntax { line: 2, column: 5 }
        );
    }

    #[test]
    fn a_wrong_command_line_says_why() {
        for (words, wanted) in [
            (&[][..], "no input files"),
            (&["--write"], "no input files"),
            (&["--check", "a.ml"], "unknown flag `--check`"),
            (&["--language"], "--language needs a value"),
            (&["--language", "cobol", "a.ml"], "unknown language `cobol`"),
        ] {
            let error = parse_args(words.iter().map(ToString::to_string)).err();
            assert_eq!(error.as_deref(), Some(wanted), "{words:?}");
        }
    }

    #[test]
    fn only_write_changes_a_file_and_the_exit_code_tells_the_outcomes_apart() {
        const DIRTY: &str = "let   x=1\n";
        const TIDY: &str = "let x = 1\n";
        for (case, name, source, write, code, left) in [
            ("tidy", "a.ml", TIDY, false, 0, TIDY),
            ("dirty", "a.ml", DIRTY, false, 1, DIRTY),
            ("rewritten", "a.ml", DIRTY, true, 0, TIDY),
            ("broken", "a.ml", "let = =\n", true, 2, "let = =\n"),
            ("not OCaml", "a.mll", DIRTY, true, 2, DIRTY),
        ] {
            let path = scratch_dir(case).join(name);
            fs::write(&path, source).unwrap();
            let args = Args {
                files: vec![path.to_string_lossy().into_owned()],
                language: None,
                write,
            };
            assert_eq!(run(&args), code, "{case}");
            assert_eq!(fs::read_to_string(&path).unwrap(), left, "{case}");
        }
    }

    #[test]
    fn a_missing_file_fails_and_the_next_one_is_still_written() {
        let scratch = scratch_dir("missing file");
        let next = scratch.join("b.ml");
        fs::write(&next, "let   x=1\n").unwrap();
        let args = Args {
            files: [scratch.join("a.ml"), next.clone()]
                .map(|path| path.to_string_lossy().into_owned())
                .to_vec(),
            language: None,
            write: true,
        };
        assert_eq!(run(&args), 2);
        assert_eq!(fs::read_to_string(&next).unwrap(), "let x = 1\n");
    }
}
