use crate::shell_subscripts::rewritten_keys;
use crate::shfmt_styles::shfmt_styles;
use alloc::collections::VecDeque;
use quality_manifest::problem::Problem;
use std::path::Path;

const SHELLS: &str = include_str!("shells.txt");

fn base_name(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

fn shebang_program(bytes: &[u8]) -> Option<&str> {
    let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let line = text
        .strip_prefix(b"#!")?
        .split(|byte| *byte == b'\n')
        .next()?;
    let mut words = core::str::from_utf8(line).ok()?.split_whitespace();
    match base_name(words.next()?) {
        "env" => env_program(words),
        program => Some(program),
    }
}

fn env_program<'line>(words: impl Iterator<Item = &'line str>) -> Option<&'line str> {
    let mut words: VecDeque<&str> = words.collect();
    skip_env_options(&mut words);
    words
        .into_iter()
        .find(|word| !word.contains('='))
        .map(base_name)
}

fn skip_env_options(words: &mut VecDeque<&str>) {
    while let Some(option) = words.pop_front_if(|word| word.starts_with('-')) {
        if option == "--" {
            return;
        }
        match cut_env_option(option) {
            ("S" | "split-string", Some(value)) if !value.is_empty() => words.push_front(value),
            ("C" | "L" | "P" | "U" | "a" | "u" | "argv0" | "chdir" | "unset", None) => {
                let _argument = words.pop_front();
            }
            _ => {}
        }
    }
}

fn cut_env_option(option: &str) -> (&str, Option<&str>) {
    if let Some(long) = option.strip_prefix("--") {
        return long
            .split_once('=')
            .map_or((long, None), |(name, value)| (name, Some(value)));
    }
    let Some(at) = option.find(['C', 'L', 'P', 'S', 'U', 'a', 'u']) else {
        return ("", None);
    };
    let (name, value) = option.split_at(at).1.split_at(1);
    (name, (!value.is_empty()).then_some(value))
}

#[must_use]
pub fn starts_shell(bytes: &[u8]) -> bool {
    shebang_program(bytes).is_some_and(|program| SHELLS.lines().any(|shell| shell == program))
}

#[must_use]
pub fn check_format(path: &str, bytes: &[u8], editorconfig: &str) -> Vec<Problem> {
    check_script(path, bytes).map_or_else(
        || rewritten_keys(bytes, &shfmt_styles(editorconfig)),
        |problem| vec![problem],
    )
}

#[must_use]
pub fn check_script(path: &str, bytes: &[u8]) -> Option<Problem> {
    let shell = Path::new(path).extension().is_some() || starts_shell(bytes);
    (!shell).then(|| {
        Problem::on_file(
            "not-a-shell-script",
            "not checked as shell: the file has no extension and its first line names no shell dx can check; start a shell script with a line such as #!/usr/bin/env bash".to_owned(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::shebang_program;
    use serde_json::Value;

    #[test]
    fn the_shebang_names_the_same_program_as_in_gazelle() {
        let cases: Vec<Value> = serde_json::from_str(include_str!(
            "../../../../../gazelle/common/testdata/shebang_cases.json"
        ))
        .expect("cases");
        for case in cases {
            let content = case["content"].as_str().expect("content");
            let program = case["program"].as_str().expect("program");
            assert_eq!(
                shebang_program(content.as_bytes()).unwrap_or_default(),
                program,
                "{content:?}"
            );
        }
    }
}
